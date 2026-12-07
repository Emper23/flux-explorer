use crate::icons::{compute_icon_key, query_windows_type_name};
use crate::file_safety::{validate_name, is_link_or_reparse_dir, rename_no_replace, copy_new};
use crate::organizer::resolve_unique_destination;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "windows")]
use std::os::windows::ffi::OsStrExt;
#[cfg(target_os = "windows")]
use std::os::windows::fs::MetadataExt;

#[cfg(target_os = "windows")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDiskFreeSpaceExW(
        lpDirectoryName: *const u16,
        lpFreeBytesAvailableToCaller: *mut u64,
        lpTotalNumberOfBytes: *mut u64,
        lpTotalNumberOfFreeBytes: *mut u64,
    ) -> i32;
    fn GetVolumeInformationW(
        lpRootPathName: *const u16,
        lpVolumeNameBuffer: *mut u16,
        nVolumeNameSize: u32,
        lpVolumeSerialNumber: *mut u32,
        lpMaximumComponentLength: *mut u32,
        lpFileSystemFlags: *mut u32,
        lpFileSystemNameBuffer: *mut u16,
        nFileSystemNameSize: u32,
    ) -> i32;
    fn ShellExecuteW(
        hwnd: isize,
        lpOperation: *const u16,
        lpFile: *const u16,
        lpParameters: *const u16,
        lpDirectory: *const u16,
        nShowCmd: i32,
    ) -> isize;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickPlace {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub icon_key: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveInfo {
    pub letter: String,
    pub mount_point: String,
    pub label: String,
    pub icon_key: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub used_percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemOverview {
    pub home_dir: String,
    pub quick_places: Vec<QuickPlace>,
    pub drives: Vec<DriveInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BreadcrumbPart {
    pub label: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub extension: String,
    pub kind_label: String,
    pub icon_kind: String,
    pub icon_key: String,
    pub size_bytes: u64,
    pub modified_ms: u64,
    pub modified_display: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectoryListing {
    pub current_path: String,
    pub parent_path: Option<String>,
    pub breadcrumbs: Vec<BreadcrumbPart>,
    pub folder_count: usize,
    pub file_count: usize,
    pub total_file_bytes: u64,
    pub entries: Vec<FileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemPreview {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub kind_label: String,
    pub icon_kind: String,
    pub size_bytes: u64,
    pub created_display: String,
    pub modified_display: String,
    pub readonly: bool,
    pub child_count: Option<usize>,
    pub preview_type: String, // "none" | "text" | "image"
    pub text_snippet: Option<String>,
    pub image_data_url: Option<String>,
    pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferResult {
    pub processed_count: usize,
    pub processed_paths: Vec<String>,
    pub skipped_count: usize,
    pub cancelled: bool,
    pub is_cut: bool,
    pub errors: Vec<String>,
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn clean_windows_path(p: &Path) -> String {
    let raw = p.to_string_lossy().into_owned();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

fn format_time(st: Option<SystemTime>, zone: &jiff::tz::TimeZone) -> (u64, String) {
    match st {
        Some(t) => {
            let ms = t
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            (ms, crate::time_utils::format_in_zone(t, zone.clone(), "%d/%m/%Y %H:%M"))
        }
        None => (0, "-".into()),
    }
}

fn classify_file(is_dir: bool, ext: &str) -> (String, String) {
    if is_dir {
        return ("File folder".into(), "folder".into());
    }
    let e = ext.to_ascii_lowercase();
    match e.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "avif" => {
            (format!("{} Image", e.to_uppercase()), "image".into())
        }
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" => {
            (format!("{} Video", e.to_uppercase()), "video".into())
        }
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "aac" => {
            (format!("{} Audio", e.to_uppercase()), "audio".into())
        }
        "zip" | "rar" | "7z" | "tar" | "gz" | "iso" => {
            (format!("{} Archive", e.to_uppercase()), "archive".into())
        }
        "pdf" => ("PDF Document".into(), "pdf".into()),
        "doc" | "docx" | "rtf" | "odt" => ("Word Document".into(), "doc".into()),
        "xls" | "xlsx" | "csv" => ("Spreadsheet".into(), "sheet".into()),
        "ppt" | "pptx" => ("Presentation".into(), "slide".into()),
        "exe" | "msi" | "bat" | "cmd" => ("Application".into(), "app".into()),
        "rs" | "py" | "js" | "ts" | "html" | "css" | "json" | "toml" | "yaml" | "yml" | "sql"
        | "xml" | "ps1" | "c" | "cpp" | "cs" | "go" | "java" => {
            (format!("{} Source", e.to_uppercase()), "code".into())
        }
        "txt" | "md" | "log" | "ini" => ("Text Document".into(), "text".into()),
        "" => ("File".into(), "file".into()),
        other => (format!("{} File", other.to_uppercase()), "file".into()),
    }
}

fn is_hidden_entry(name: &str, meta: &fs::Metadata) -> bool {
    if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("thumbs.db") {
        return true;
    }
    #[cfg(target_os = "windows")]
    {
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
        let attrs = meta.file_attributes();
        if (attrs & FILE_ATTRIBUTE_HIDDEN) != 0 || (attrs & FILE_ATTRIBUTE_SYSTEM) != 0 {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedPin {
    pub label: String,
    pub path: String,
}

pub fn default_quick_places() -> Vec<QuickPlace> {
    let mut quick_places = Vec::new();
    let push_place =
        |list: &mut Vec<QuickPlace>, id: &str, label: &str, icon: &str, opt: Option<PathBuf>| {
            if let Some(p) = opt {
                if p.exists() {
                    let clean_p = clean_windows_path(&p);
                    list.push(QuickPlace {
                        id: id.into(),
                        label: label.into(),
                        icon: icon.into(),
                        icon_key: format!("path:{clean_p}"),
                        path: clean_p,
                    });
                }
            }
        };

    push_place(&mut quick_places, "desktop", "Desktop", "desktop", dirs::desktop_dir());
    push_place(&mut quick_places, "downloads", "Downloads", "downloads", dirs::download_dir());
    push_place(&mut quick_places, "documents", "Documents", "documents", dirs::document_dir());
    push_place(&mut quick_places, "pictures", "Pictures", "pictures", dirs::picture_dir());
    push_place(&mut quick_places, "music", "Music", "music", dirs::audio_dir());
    push_place(&mut quick_places, "videos", "Videos", "videos", dirs::video_dir());
    quick_places
}

pub fn load_pinned_places(pins_file: &Path) -> Vec<QuickPlace> {
    if let Ok(raw) = fs::read_to_string(pins_file) {
        if let Ok(saved) = serde_json::from_str::<Vec<SavedPin>>(&raw) {
            return saved
                .into_iter()
                .filter(|s| Path::new(&s.path).is_dir())
                .enumerate()
                .map(|(idx, s)| {
                    let clean_p = clean_windows_path(Path::new(&s.path));
                    QuickPlace {
                        id: format!("pin_{idx}"),
                        label: s.label,
                        icon: "folder".into(),
                        icon_key: format!("path:{clean_p}"),
                        path: clean_p,
                    }
                })
                .collect();
        }
    }

    let defaults = default_quick_places();
    let _ = save_pinned_places(pins_file, &defaults);
    defaults
}

fn save_pinned_places(pins_file: &Path, places: &[QuickPlace]) -> Result<(), String> {
    if let Some(parent) = pins_file.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("สร้างโฟลเดอร์ตั้งค่าหมุดไม่สำเร็จ: {e}"))?;
    }
    let serializable: Vec<SavedPin> = places
        .iter()
        .map(|p| SavedPin {
            label: p.label.clone(),
            path: p.path.clone(),
        })
        .collect();
    let json = serde_json::to_string_pretty(&serializable)
        .map_err(|e| format!("แปลงข้อมูลหมุดไม่สำเร็จ: {e}"))?;
    crate::persistence::atomic_write(pins_file, json.as_bytes()).map_err(|e| format!("บันทึกข้อมูลหมุดไม่สำเร็จ: {e}"))
}

pub fn pin_folder_to_quick_access(folder_path: &str, pins_file: &Path) -> Result<Vec<QuickPlace>, String> {
    let p = Path::new(folder_path);
    if !p.exists() || !p.is_dir() {
        return Err("สามารถปักหมุดได้เฉพาะโฟลเดอร์ที่มีอยู่จริงเท่านั้น".into());
    }
    let canonical = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let clean_p = clean_windows_path(&canonical);

    let mut current = load_pinned_places(pins_file);
    if current
        .iter()
        .any(|item| item.path.eq_ignore_ascii_case(&clean_p))
    {
        return Ok(current);
    }

    let label = Path::new(&clean_p)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| clean_p.clone());

    current.push(QuickPlace {
        id: format!("pin_{}", current.len()),
        label,
        icon: "folder".into(),
        icon_key: format!("path:{clean_p}"),
        path: clean_p,
    });

    save_pinned_places(pins_file, &current)?;
    Ok(current)
}

pub fn unpin_folder_from_quick_access(folder_path: &str, pins_file: &Path) -> Result<Vec<QuickPlace>, String> {
    let clean_target = clean_windows_path(Path::new(folder_path));
    let mut current = load_pinned_places(pins_file);
    current.retain(|item| !item.path.eq_ignore_ascii_case(&clean_target));
    save_pinned_places(pins_file, &current)?;
    Ok(current)
}

pub fn get_system_overview(pins_file: Option<&Path>) -> SystemOverview {
    let quick_places = match pins_file {
        Some(pf) => load_pinned_places(pf),
        None => default_quick_places(),
    };

    let mut drives = Vec::new();
    #[cfg(target_os = "windows")]
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26u8 {
            if (mask & (1 << i)) != 0 {
                let letter_char = (b'A' + i) as char;
                let mount = format!("{letter_char}:\\");
                let wide_mount = to_wide_null(&mount);

                let mut free_avail = 0u64;
                let mut total_bytes = 0u64;
                let mut total_free = 0u64;

                let ok_space = GetDiskFreeSpaceExW(
                    wide_mount.as_ptr(),
                    &mut free_avail,
                    &mut total_bytes,
                    &mut total_free,
                );

                if ok_space == 0 {
                    continue;
                }

                let mut vol_buf = [0u16; 128];
                let ok_vol = GetVolumeInformationW(
                    wide_mount.as_ptr(),
                    vol_buf.as_mut_ptr(),
                    vol_buf.len() as u32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                );

                let vol_name = if ok_vol != 0 {
                    let end = vol_buf.iter().position(|&c| c == 0).unwrap_or(0);
                    let parsed = String::from_utf16_lossy(&vol_buf[..end]).trim().to_string();
                    if parsed.is_empty() {
                        "Local Disk".into()
                    } else {
                        parsed
                    }
                } else {
                    "Local Disk".into()
                };

                let used_bytes = total_bytes.saturating_sub(total_free);
                let used_percent = if total_bytes > 0 {
                    ((used_bytes as f64 / total_bytes as f64) * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };

                drives.push(DriveInfo {
                    letter: format!("{letter_char}:"),
                    icon_key: format!("path:{mount}"),
                    mount_point: mount,
                    label: format!("{vol_name} ({letter_char}:)"),
                    total_bytes,
                    free_bytes: total_free,
                    used_bytes,
                    used_percent,
                });
            }
        }
    }

    let home_dir = dirs::home_dir()
        .map(|p| clean_windows_path(&p))
        .unwrap_or_else(|| "C:\\".into());

    SystemOverview {
        home_dir,
        quick_places,
        drives,
    }
}

fn build_breadcrumbs(path: &Path) -> Vec<BreadcrumbPart> {
    let mut crumbs = Vec::new();
    let mut accumulated = PathBuf::new();

    for comp in path.components() {
        match comp {
            Component::Prefix(prefix) => {
                let s = prefix.as_os_str().to_string_lossy().into_owned();
                let clean = s.strip_prefix(r"\\?\").unwrap_or(&s).to_string();
                accumulated.push(format!("{clean}\\"));
                crumbs.push(BreadcrumbPart {
                    label: clean,
                    path: clean_windows_path(&accumulated),
                });
            }
            Component::RootDir => {
                if accumulated.as_os_str().is_empty() {
                    accumulated.push("\\");
                }
            }
            Component::Normal(part) => {
                accumulated.push(part);
                crumbs.push(BreadcrumbPart {
                    label: part.to_string_lossy().into_owned(),
                    path: clean_windows_path(&accumulated),
                });
            }
            _ => {}
        }
    }

    crumbs
}

pub fn list_directory_contents(raw_path: &str, show_hidden: bool) -> Result<DirectoryListing, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("กรุณาระบุเส้นทางโฟลเดอร์".into());
    }

    let target = PathBuf::from(trimmed);
    if !target.exists() {
        return Err(format!("ไม่พบโฟลเดอร์: {trimmed}"));
    }
    if !target.is_dir() {
        return Err(format!("เส้นทางนี้ไม่ใช่โฟลเดอร์: {trimmed}"));
    }

    let canonical = fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
    let clean_current = clean_windows_path(&canonical);
    let clean_path_obj = PathBuf::from(&clean_current);

    let parent_path = clean_path_obj.parent().and_then(|p| {
        let s = clean_windows_path(p);
        if s.is_empty() || s == clean_current {
            None
        } else {
            Some(s)
        }
    });

    let breadcrumbs = build_breadcrumbs(&clean_path_obj);

    let rd = fs::read_dir(&clean_path_obj)
        .map_err(|e| format!("ไม่สามารถเปิดอ่านโฟลเดอร์ได้ ({e})"))?;

    let mut entries = Vec::new();
    let mut folder_count = 0usize;
    let mut file_count = 0usize;
    let mut total_file_bytes = 0u64;
    let mut type_label_cache: HashMap<String, String> = HashMap::new();
    let zone = jiff::tz::TimeZone::system();

    for item_res in rd {
        let entry = match item_res {
            Ok(e) => e,
            Err(_) => continue,
        };

        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };

        let name = entry.file_name().to_string_lossy().into_owned();
        let is_hidden = is_hidden_entry(&name, &meta);
        if is_hidden && !show_hidden {
            continue;
        }

        let is_dir = meta.is_dir();
        let path_str = clean_windows_path(&entry.path());
        let extension = if is_dir {
            String::new()
        } else {
            entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
        };

        let (fallback_kind, icon_kind) = classify_file(is_dir, &extension);
        let custom_dir_attr = {
            #[cfg(target_os = "windows")]
            {
                is_dir && (meta.file_attributes() & (0x1 | 0x4)) != 0
            }
            #[cfg(not(target_os = "windows"))]
            {
                false
            }
        };
        let icon_key = compute_icon_key(&path_str, is_dir, &extension, custom_dir_attr);

        let kind_label = {
            #[cfg(target_os = "windows")]
            {
                let cache_k = if is_dir {
                    "dir".to_string()
                } else if extension == "lnk" || extension == "url" {
                    format!("special:{extension}")
                } else {
                    format!("ext:{extension}")
                };
                if let Some(cached) = type_label_cache.get(&cache_k) {
                    cached.clone()
                } else {
                    let resolved = query_windows_type_name(&path_str, is_dir, &extension)
                        .unwrap_or_else(|| fallback_kind.clone());
                    type_label_cache.insert(cache_k, resolved.clone());
                    resolved
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                fallback_kind
            }
        };

        let size_bytes = if is_dir { 0 } else { meta.len() };
        let (modified_ms, modified_display) = format_time(meta.modified().ok(), &zone);

        if is_dir {
            folder_count += 1;
        } else {
            file_count += 1;
            total_file_bytes = total_file_bytes.saturating_add(size_bytes);
        }

        entries.push(FileEntry {
            name,
            path: path_str,
            is_dir,
            is_hidden,
            extension,
            kind_label,
            icon_kind,
            icon_key,
            size_bytes,
            modified_ms,
            modified_display,
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(DirectoryListing {
        current_path: clean_current,
        parent_path,
        breadcrumbs,
        folder_count,
        file_count,
        total_file_bytes,
        entries,
    })
}

pub fn open_item_default(path: &str) -> Result<(), String> {
    let target = Path::new(path);
    if !target.exists() {
        return Err(format!("ไม่พบไฟล์หรือโฟลเดอร์: {path}"));
    }

    #[cfg(target_os = "windows")]
    unsafe {
        let op = to_wide_null("open");
        let file = to_wide_null(path);
        let dir = target
            .parent()
            .map(|p| to_wide_null(&clean_windows_path(p)))
            .unwrap_or_else(|| vec![0]);

        let code = ShellExecuteW(
            0,
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            dir.as_ptr(),
            1, // SW_SHOWNORMAL
        );
        if code <= 32 {
            return Err(format!("Windows ไม่สามารถเปิดไฟล์นี้ได้ (รหัส {code})"));
        }
    }

    Ok(())
}

pub fn open_terminal_in_dir(dir_path: &str) -> Result<(), String> {
    let target = Path::new(dir_path);
    if !target.exists() || !target.is_dir() {
        return Err(format!("ไม่พบโฟลเดอร์: {dir_path}"));
    }

    #[cfg(target_os = "windows")]
    {
        let wt = Command::new("wt.exe").arg("-d").arg(dir_path).spawn();
        if wt.is_ok() {
            return Ok(());
        }
        Command::new("powershell.exe")
            .args(["-NoExit", "-Command", &format!("Set-Location -LiteralPath '{}'", dir_path.replace('\'', "''"))])
            .spawn()
            .map_err(|e| format!("เปิด PowerShell ไม่สำเร็จ: {e}"))?;
    }

    Ok(())
}

fn validate_single_name(name: &str) -> Result<String, String> {
    validate_name(name)
}

pub fn create_new_folder(parent_dir: &str, name: &str) -> Result<String, String> {
    let valid_name = validate_single_name(name)?;
    let parent = Path::new(parent_dir);
    if !parent.is_dir() {
        return Err("ไม่พบโฟลเดอร์ปลายทาง".into());
    }

    let dest = resolve_unique_destination(parent, &valid_name);
    fs::create_dir(&dest).map_err(|e| format!("สร้างโฟลเดอร์ไม่สำเร็จ: {e}"))?;
    Ok(clean_windows_path(&dest))
}

pub fn create_new_file(parent_dir: &str, name: &str) -> Result<String, String> {
    let valid_name = validate_single_name(name)?;
    let parent = Path::new(parent_dir);
    if !parent.is_dir() {
        return Err("ไม่พบโฟลเดอร์ปลายทาง".into());
    }

    let dest = resolve_unique_destination(parent, &valid_name);
    File::create_new(&dest).map_err(|e| format!("สร้างไฟล์ไม่สำเร็จ: {e}"))?;
    Ok(clean_windows_path(&dest))
}

#[cfg(windows)]
fn save_shortcut(destination: &Path, target: &Path) -> Result<(), String> {
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    let target = target.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    let dest = destination.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(|e| e.to_string())?;
        let result = (|| -> windows::core::Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(PCWSTR(target.as_ptr()))?;
            link.cast::<IPersistFile>()?.Save(PCWSTR(dest.as_ptr()), true)
        })();
        CoUninitialize();
        result.map_err(|e| format!("สร้างทางลัดไม่สำเร็จ: {e}"))
    }
}

pub fn create_from_template(parent: &Path, name: &str, kind: &str, target: Option<&str>) -> Result<String, String> {
    let mut name = validate_single_name(name)?;
    let ext = match kind {
        "shortcut" => "lnk", "bitmap" => "bmp", "mql5" => "mq5", "text" => "txt", "zip" => "zip",
        _ => return Err("ชนิดไฟล์ไม่ถูกต้อง".into()),
    };
    if !name.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
        name.push('.');
        name.push_str(ext);
    }
    if !parent.is_dir() { return Err("ไม่พบโฟลเดอร์ปลายทาง".into()); }
    let target = Path::new(target.unwrap_or("").trim().trim_matches('"'));
    if kind == "shortcut" && !(target.is_absolute() && target.exists()) {
        return Err("ระบุเส้นทางเต็มของไฟล์หรือโฟลเดอร์ที่มีอยู่".into());
    }
    let dest = resolve_unique_destination(parent, &name);
    let mut file = File::create_new(&dest).map_err(|e| format!("สร้างไฟล์ไม่สำเร็จ: {e}"))?;
    let result = if kind == "shortcut" {
        drop(file);
        #[cfg(windows)]
        { save_shortcut(&dest, target) }
        #[cfg(not(windows))]
        { Err("ทางลัด .lnk ต้องใช้ Windows".into()) }
    } else {
        // A 1×1 white 24-bit BMP, including row padding.
        let mut bmp = [0u8; 58];
        bmp[..2].copy_from_slice(b"BM");
        bmp[2] = 58;
        bmp[10] = 54;
        bmp[14] = 40;
        bmp[18] = 1;
        bmp[22] = 1;
        bmp[26] = 1;
        bmp[28] = 24;
        bmp[34] = 4;
        bmp[54..57].fill(255);
        let mut zip = [0u8; 22]; // End-of-central-directory record for an empty ZIP.
        zip[..4].copy_from_slice(b"PK\x05\x06");
        let bytes: &[u8] = match kind {
            "bitmap" => &bmp,
            "zip" => &zip,
            "mql5" => b"void OnStart()\r\n{\r\n}\r\n",
            _ => &[],
        };
        let written = file.write_all(bytes).map_err(|e| e.to_string());
        drop(file);
        written
    };
    if let Err(e) = result {
        fs::remove_file(&dest).map_err(|cleanup| format!("{e} (ลบไฟล์ที่สร้างค้างไว้ไม่ได้: {cleanup})"))?;
        return Err(e);
    }
    Ok(clean_windows_path(&dest))
}

pub fn rename_entry(old_path: &str, new_name: &str) -> Result<String, String> {
    let valid_name = validate_single_name(new_name)?;
    let src = Path::new(old_path);
    if !src.exists() {
        return Err("ไม่พบไฟล์หรือโฟลเดอร์ต้นทาง".into());
    }
    let parent = src
        .parent()
        .ok_or_else(|| "ไม่สามารถเปลี่ยนชื่อไดรฟ์หลักได้".to_string())?;

    let dst = parent.join(&valid_name);
    let same_case_insensitive = src
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case(&valid_name))
        .unwrap_or(false);

    if dst.exists() && !same_case_insensitive {
        return Err(format!("มีชื่อ '{valid_name}' อยู่แล้วในโฟลเดอร์นี้"));
    }

    if src == dst { return Ok(clean_windows_path(src)); }
    rename_no_replace(src, &dst).map_err(|e| format!("เปลี่ยนชื่อไม่สำเร็จ: {e}"))?;
    Ok(clean_windows_path(&dst))
}

fn copy_dir_recursive(src: &Path, dst: &Path, job: Option<&crate::transfers::TransferJob>) -> Result<(), String> {
    if let Some(job) = job { job.check()?; }
    let meta = fs::symlink_metadata(src).map_err(|e| e.to_string())?;
    if is_link_or_reparse_dir(&meta) {
        return Err(format!("ไม่รองรับการคัดลอกลิงก์หรือ junction: {}", src.display()));
    }
    fs::create_dir(dst).map_err(|e| format!("สร้างโฟลเดอร์ {} ไม่สำเร็จ: {e}", dst.display()))?;
    let rd = fs::read_dir(src).map_err(|e| format!("อ่านโฟลเดอร์ {} ไม่สำเร็จ: {e}", src.display()))?;

    for item_res in rd {
        if let Some(job) = job { job.check()?; }
        let entry = item_res.map_err(|e| e.to_string())?;
        let child_src = entry.path();
        let child_dst = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&child_src).map_err(|e| e.to_string())?;
        if is_link_or_reparse_dir(&meta) {
            return Err(format!("ไม่รองรับการคัดลอกลิงก์หรือ junction: {}", child_src.display()));
        }
        if meta.is_dir() {
            copy_dir_recursive(&child_src, &child_dst, job)?;
        } else if meta.is_file() {
            match job {
                Some(job) => job.copy(&child_src, &child_dst)?,
                None => copy_new(&child_src, &child_dst).map_err(|e| e.to_string())?,
            }
        } else {
            return Err(format!("ไม่รองรับชนิดไฟล์: {}", child_src.display()));
        }
    }
    Ok(())
}

pub fn paste_transfer_items(
    sources: &[String],
    destination_dir: &str,
    is_cut: bool,
) -> Result<TransferResult, String> {
    paste_transfer_controlled(sources, destination_dir, is_cut, None)
}

pub(crate) fn paste_transfer_controlled(
    sources: &[String],
    destination_dir: &str,
    is_cut: bool,
    job: Option<&crate::transfers::TransferJob>,
) -> Result<TransferResult, String> {
    let dest_root = Path::new(destination_dir);
    if !dest_root.exists() || !dest_root.is_dir() {
        return Err("ไม่พบโฟลเดอร์ปลายทางที่จะวาง".into());
    }

    let canon_dest = fs::canonicalize(dest_root).map_err(|e| format!("ไม่สามารถตรวจสอบปลายทาง: {e}"))?;
    let mut processed_count = 0usize;
    let mut processed_paths = Vec::new();
    let mut skipped_count = 0usize;
    let mut errors = Vec::new();

    for raw_src in sources {
        if job.is_some_and(|j| j.cancelled()) { break; }
        let src = Path::new(raw_src);
        if let Some(j) = job { j.begin(src); }
        // Count attempts, including skipped/failed entries, on every exit from the iteration.
        struct Attempt<'a>(Option<&'a crate::transfers::TransferJob>);
        impl Drop for Attempt<'_> {
            fn drop(&mut self) { if let Some(j) = self.0 { j.complete(); } }
        }
        let _attempt = Attempt(job);
        if !src.exists() {
            errors.push(format!("{raw_src}: ไม่พบต้นทาง"));
            continue;
        }

        let file_name = match src.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => {
                errors.push(format!("{raw_src}: ชื่อไม่ถูกต้อง"));
                continue;
            }
        };

        let canon_src = match fs::canonicalize(src) {
            Ok(p) => p,
            Err(e) => { errors.push(format!("{file_name}: {e}")); continue; }
        };
        if src.is_dir() && canon_dest.starts_with(&canon_src) {
            errors.push(format!("{file_name}: ไม่สามารถวางโฟลเดอร์ซ้อนไว้ในตัวเองได้"));
            continue;
        }

        // หากกด Cut แล้ววางในโฟลเดอร์เดิม ไม่ต้องย้ายซ้ำ
        if is_cut {
            if let Some(src_parent) = canon_src.parent() {
                if src_parent == canon_dest.as_path() {
                    processed_count += 1;
                    processed_paths.push(raw_src.clone());
                    continue;
                }
            }
        }

        let candidate = dest_root.join(file_name);
        if job.is_some_and(|j| j.skip_conflicts()) && fs::symlink_metadata(&candidate).is_ok() {
            skipped_count += 1;
            continue;
        }
        let final_dest = resolve_unique_destination(dest_root, file_name);
        if job.is_some_and(|j| j.skip_conflicts()) && final_dest != candidate {
            skipped_count += 1;
            continue;
        }
        if job.is_some_and(|j| j.cancelled()) { break; }

        let op_res = if is_cut {
            rename_no_replace(src, &final_dest).map_err(|e| {
                format!("ย้ายไม่สำเร็จ: {e} (ต้นทางไม่ถูกลบ; หากข้ามไดรฟ์ ให้คัดลอกและตรวจสอบก่อนลบเอง)")
            })
        } else {
            match fs::symlink_metadata(src) {
                Ok(meta) if is_link_or_reparse_dir(&meta) => Err("ไม่รองรับการคัดลอกลิงก์หรือ junction".into()),
                Ok(meta) if meta.is_dir() => copy_dir_recursive(src, &final_dest, job).map_err(|e| {
                    format!("{e} (อาจมีโฟลเดอร์ปลายทางที่คัดลอกไม่ครบ; ต้นทางไม่ถูกลบ)")
                }),
                Ok(meta) if meta.is_file() => match job {
                    Some(job) => job.copy(src, &final_dest),
                    None => copy_new(src, &final_dest).map_err(|e| e.to_string()),
                },
                Ok(_) => Err("ไม่รองรับชนิดไฟล์นี้".into()),
                Err(e) => Err(e.to_string()),
            }
        };

        match op_res {
            Ok(()) => { processed_count += 1; processed_paths.push(raw_src.clone()); }
            Err(err_msg) => errors.push(format!("{file_name}: {err_msg}")),
        }
    }

    Ok(TransferResult {
        processed_count,
        processed_paths,
        skipped_count,
        cancelled: job.is_some_and(|j| j.cancelled()),
        is_cut,
        errors,
    })
}

pub fn search_files_recursive(
    root_dir: &str,
    query: &str,
    show_hidden: bool,
    max_results: usize,
) -> Result<Vec<FileEntry>, String> {
    let root = Path::new(root_dir);
    if !root.is_dir() {
        return Err("ไม่พบโฟลเดอร์ที่จะค้นหา".into());
    }

    let q_lower = query.trim().to_lowercase();
    if q_lower.is_empty() {
        return Ok(Vec::new());
    }

    let mut results = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    let zone = jiff::tz::TimeZone::system();

    while let Some(dir) = stack.pop() {
        if results.len() >= max_results {
            break;
        }
        let rd = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };

        for entry_res in rd {
            if results.len() >= max_results {
                break;
            }
            let entry = match entry_res {
                Ok(e) => e,
                Err(_) => continue,
            };
            let ft = match entry.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            let meta = match fs::symlink_metadata(entry.path()) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if is_link_or_reparse_dir(&meta) {
                continue;
            }

            let name = entry.file_name().to_string_lossy().into_owned();
            let hidden = is_hidden_entry(&name, &meta);
            if hidden && !show_hidden {
                continue;
            }

            let is_dir = ft.is_dir();
            if is_dir {
                let lower_dir = name.to_ascii_lowercase();
                if !matches!(lower_dir.as_str(), "$recycle.bin" | "system volume information" | ".git" | "node_modules" | "target") {
                    stack.push(entry.path());
                }
            }

            if name.to_lowercase().contains(&q_lower) {
                let ext = if is_dir {
                    String::new()
                } else {
                    entry
                        .path()
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase()
                };
                let (kind_label, icon_kind) = classify_file(is_dir, &ext);
                let clean_p = clean_windows_path(&entry.path());
                let icon_key = compute_icon_key(&clean_p, is_dir, &ext, false);
                let size_bytes = if is_dir { 0 } else { meta.len() };
                let (modified_ms, modified_display) = format_time(meta.modified().ok(), &zone);

                results.push(FileEntry {
                    name,
                    path: clean_p,
                    is_dir,
                    is_hidden: hidden,
                    extension: ext,
                    kind_label,
                    icon_kind,
                    icon_key,
                    size_bytes,
                    modified_ms,
                    modified_display,
                });
            }
        }
    }

    Ok(results)
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn inspect_item_details(
    raw_path: &str,
    icon_cache: Option<&crate::icons::IconCache>,
) -> Result<ItemPreview, String> {
    let p = Path::new(raw_path);
    if !p.exists() {
        return Err("ไม่พบไฟล์หรือโฟลเดอร์".into());
    }

    let meta = fs::metadata(p).map_err(|e| format!("อ่านข้อมูลไฟล์ไม่สำเร็จ: {e}"))?;
    let is_dir = meta.is_dir();
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| clean_windows_path(p));

    let ext = if is_dir {
        String::new()
    } else {
        p.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    };

    let clean_p = clean_windows_path(p);
    let (fallback_kind, icon_kind) = classify_file(is_dir, &ext);
    let kind_label = {
        #[cfg(target_os = "windows")]
        {
            query_windows_type_name(&clean_p, is_dir, &ext).unwrap_or(fallback_kind)
        }
        #[cfg(not(target_os = "windows"))]
        {
            fallback_kind
        }
    };
    let zone = jiff::tz::TimeZone::system();
    let (_, created_display) = format_time(meta.created().ok(), &zone);
    let (_, modified_display) = format_time(meta.modified().ok(), &zone);
    let readonly = meta.permissions().readonly();

    let child_count = if is_dir {
        fs::read_dir(p).ok().map(|rd| rd.count())
    } else {
        None
    };

    let size_bytes = if is_dir { 0 } else { meta.len() };
    let mut preview_type = "none".to_string();
    let mut text_snippet = None;
    let mut image_data_url = None;

    if !is_dir {
        let text_exts = [
            "txt", "md", "rs", "py", "js", "ts", "json", "html", "css", "toml", "yaml", "yml",
            "ini", "log", "csv", "xml", "bat", "cmd", "ps1", "sql", "gitignore",
        ];
        let image_exts = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico"];

        if text_exts.contains(&ext.as_str()) && size_bytes <= 5 * 1024 * 1024 {
            if let Ok(mut f) = File::open(p) {
                let mut buf = vec![0u8; 8192];
                if let Ok(n) = f.read(&mut buf) {
                    preview_type = "text".into();
                    text_snippet = Some(String::from_utf8_lossy(&buf[..n]).into_owned());
                }
            }
        } else if image_exts.contains(&ext.as_str()) && size_bytes > 0 && size_bytes <= 8 * 1024 * 1024 {
            if let Ok(bytes) = fs::read(p) {
                let mime = match ext.as_str() {
                    "png" => "image/png",
                    "jpg" | "jpeg" => "image/jpeg",
                    "gif" => "image/gif",
                    "webp" => "image/webp",
                    "svg" => "image/svg+xml",
                    "bmp" => "image/bmp",
                    "ico" => "image/x-icon",
                    _ => "application/octet-stream",
                };
                preview_type = "image".into();
                image_data_url = Some(format!("data:{mime};base64,{}", encode_base64(&bytes)));
            }
        }
    }

    let icon_data_url = if preview_type == "none" {
        if let Some(cache) = icon_cache {
            let key = compute_icon_key(&clean_p, is_dir, &ext, is_dir);
            let batch_item = crate::icons::IconBatchItem {
                key,
                path: clean_p.clone(),
                is_dir,
                extension: ext.clone(),
            };
            cache
                .resolve_single(&batch_item, true)
                .or_else(|| cache.resolve_single(&batch_item, false))
        } else {
            None
        }
    } else {
        None
    };

    Ok(ItemPreview {
        name,
        path: clean_p,
        is_dir,
        kind_label,
        icon_kind,
        size_bytes,
        created_display,
        modified_display,
        readonly,
        child_count,
        preview_type,
        text_snippet,
        image_data_url,
        icon_data_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn creates_readable_windows_templates() {
        let root = std::env::temp_dir().join(format!("tidy_new_menu_{}", crate::time_utils::now_nanos()));
        fs::create_dir(&root).unwrap();
        let target = create_from_template(&root, "ทดสอบ", "text", None).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"");
        assert!(create_from_template(&root, "ทดสอบ.txt", "text", None).unwrap().ends_with("ทดสอบ (1).txt"));
        let script = create_from_template(&root, "Script", "mql5", None).unwrap();
        assert!(fs::read_to_string(script).unwrap().contains("void OnStart()"));
        let zip = create_from_template(&root, "archive.zip", "zip", None).unwrap();
        let bmp = create_from_template(&root, "image", "bitmap", None).unwrap();
        let link = create_from_template(&root, "link", "shortcut", Some(&target)).unwrap();
        assert!(create_from_template(&root, "invalid", "shortcut", None).is_err());
        let result = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", r#"
                $ErrorActionPreference = 'Stop'
                Add-Type -AssemblyName System.IO.Compression.FileSystem
                Add-Type -AssemblyName System.Drawing
                $zip = [IO.Compression.ZipFile]::OpenRead($env:TEST_ZIP)
                try { if ($zip.Entries.Count -ne 0) { throw 'ZIP entries' } } finally { $zip.Dispose() }
                $bmp = [Drawing.Bitmap]::FromFile($env:TEST_BMP)
                try { if ($bmp.Width -ne 1 -or $bmp.Height -ne 1) { throw 'BMP size' } } finally { $bmp.Dispose() }
                $path = (New-Object -ComObject WScript.Shell).CreateShortcut($env:TEST_LINK).TargetPath
                if ($path -ne $env:TEST_TARGET) { throw 'Shortcut target' }
            "#])
            .env("TEST_ZIP", zip).env("TEST_BMP", bmp)
            .env("TEST_LINK", link).env("TEST_TARGET", target).output().unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    }

    #[test]
    fn explorer_crud_copy_rename_and_search_work() {
        let temp_root = std::env::temp_dir().join(format!(
            "tidyexplorer_test_{}",
            crate::time_utils::now_nanos()
        ));
        fs::create_dir_all(&temp_root).unwrap();
        let root_str = clean_windows_path(&temp_root);

        // 1. สร้างโฟลเดอร์และไฟล์ใหม่
        let folder_a = create_new_folder(&root_str, "Projects").unwrap();
        let file_a = create_new_file(&root_str, "readme.txt").unwrap();
        fs::write(&file_a, "Hello Explorer").unwrap();

        // 2. อ่านรายการในโฟลเดอร์
        let listing = list_directory_contents(&root_str, false).unwrap();
        assert_eq!(listing.folder_count, 1);
        assert_eq!(listing.file_count, 1);

        // 3. คัดลอกไฟล์เข้าไปใน Projects
        let copy_res = paste_transfer_items(&[file_a.clone()], &folder_a, false).unwrap();
        assert_eq!(copy_res.processed_count, 1);
        assert!(Path::new(&folder_a).join("readme.txt").exists());

        // 4. เปลี่ยนชื่อไฟล์ต้นฉบับ
        let renamed = rename_entry(&file_a, "notes.txt").unwrap();
        assert!(Path::new(&renamed).exists());

        // 5. ค้นหาเชิงลึก
        let found = search_files_recursive(&root_str, "readme", false, 50).unwrap();
        assert_eq!(found.len(), 1);

        // 6. ตรวจตัวอย่างเนื้อหาข้อความ
        let inspected = inspect_item_details(&renamed, None).unwrap();
        assert_eq!(inspected.preview_type, "text");
        assert_eq!(inspected.text_snippet.as_deref(), Some("Hello Explorer"));

        // 7. ทดสอบปักหมุดและถอนหมุดโฟลเดอร์ (Pin / Unpin Quick Access)
        let pins_file = temp_root.join("pins.json");
        save_pinned_places(&pins_file, &[]).unwrap();
        let after_pin = pin_folder_to_quick_access(&folder_a, &pins_file).unwrap();
        assert_eq!(after_pin.len(), 1);
        assert_eq!(after_pin[0].label, "Projects");
        let after_unpin = unpin_folder_from_quick_access(&folder_a, &pins_file).unwrap();
        assert_eq!(after_unpin.len(), 0);

        let _ = fs::remove_dir_all(&temp_root);
    }
}
