pub mod duplicates;
pub mod explorer;
mod file_safety;
mod persistence;
mod native_clipboard;
mod transfers;
mod time_utils;
#[cfg(windows)]
mod folder_default;
mod folder_launch;
pub mod icons;
pub mod organizer;
pub mod rules;
pub mod watcher;

use duplicates::{move_files_to_recycle_bin, scan_duplicates_in_folder, DuplicateReport, TrashResult};
use explorer::{
    create_new_file, create_new_folder, get_system_overview, inspect_item_details,
    list_directory_contents, open_item_default, open_terminal_in_dir,
    pin_folder_to_quick_access, rename_entry, search_files_recursive,
    unpin_folder_from_quick_access, DirectoryListing, FileEntry, ItemPreview, QuickPlace,
    SystemOverview, TransferResult,
};
use icons::{IconBatchItem, IconCache};
use organizer::{
    load_history, organize_reviewed_folder, preview_folder, undo_batch_for_folder, BatchRecord, PreviewReport,
    UndoResult,
};
use rules::{load_rules, save_rules_to_disk, CategoryRule};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tauri::State;
use watcher::{WatcherController, WatcherStatus};
use tauri::{Emitter, Manager};

pub struct AppPaths {
    pub rules_file: PathBuf,
    pub history_file: PathBuf,
    pub pins_file: PathBuf,
}

impl AppPaths {
    fn init() -> Self {
        #[cfg(not(feature = "isolated-test-profile"))]
        let base = dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("TidyVault");
        // Compiled only into explicit test builds. Never fall back to real user data.
        #[cfg(feature = "isolated-test-profile")]
        let base = {
            let root = std::env::var_os("FLUX_TEST_PROFILE")
                .map(PathBuf::from).and_then(|p| std::fs::canonicalize(p).ok())
                .expect("Isolated test build requires an existing FLUX_TEST_PROFILE");
            let temp = std::fs::canonicalize(std::env::temp_dir()).expect("Temporary directory unavailable");
            assert!(root.starts_with(&temp) && root != temp &&
                root.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("FluxNativeTest-") || n.starts_with("FluxCdpTest-")),
                "Isolated test profile must be a dedicated Flux temporary directory");
            root.join("app-data")
        };
        Self {
            rules_file: base.join("rules.json"),
            history_file: base.join("history.json"),
            pins_file: base.join("pins.json"),
        }
    }
}

#[tauri::command]
fn get_explorer_overview(paths: State<'_, AppPaths>) -> SystemOverview {
    get_system_overview(Some(&paths.pins_file))
}

#[tauri::command]
fn pin_folder_cmd(path: String, paths: State<'_, AppPaths>) -> Result<Vec<QuickPlace>, String> {
    pin_folder_to_quick_access(&path, &paths.pins_file)
}

#[tauri::command]
fn unpin_folder_cmd(path: String, paths: State<'_, AppPaths>) -> Result<Vec<QuickPlace>, String> {
    unpin_folder_from_quick_access(&path, &paths.pins_file)
}

#[tauri::command]
async fn get_thumbnails_batch(
    paths: Vec<String>,
    size_px: i32,
    icon_cache: State<'_, Arc<IconCache>>,
) -> Result<HashMap<String, String>, String> {
    let cache = Arc::clone(&icon_cache);
    tauri::async_runtime::spawn_blocking(move || Ok(cache.resolve_thumbnails(&paths, size_px)))
        .await
        .map_err(|e| format!("ดึงภาพย่อขัดข้อง: {e}"))?
}

#[tauri::command]
async fn get_icons_batch(
    items: Vec<IconBatchItem>,
    icon_cache: State<'_, Arc<IconCache>>,
) -> Result<HashMap<String, String>, String> {
    let cache = Arc::clone(&icon_cache);
    tauri::async_runtime::spawn_blocking(move || Ok(cache.resolve_batch(&items, false)))
        .await
        .map_err(|e| format!("ดึงไอคอนขัดข้อง: {e}"))?
}

#[tauri::command]
async fn list_directory(path: String, show_hidden: bool) -> Result<DirectoryListing, String> {
    tauri::async_runtime::spawn_blocking(move || list_directory_contents(&path, show_hidden))
        .await
        .map_err(|e| format!("เกิดข้อผิดพลาดในการอ่านโฟลเดอร์: {e}"))?
}

#[tauri::command]
fn open_item(path: String) -> Result<(), String> {
    open_item_default(&path)
}

#[tauri::command]
fn open_terminal(path: String) -> Result<(), String> {
    open_terminal_in_dir(&path)
}

#[tauri::command]
fn open_in_native_explorer(path: String) -> Result<(), String> {
    let target = Path::new(&path);
    if !target.exists() {
        return Err(format!("ไม่พบเส้นทาง: {path}"));
    }
    #[cfg(target_os = "windows")]
    {
        if target.is_file() {
            Command::new("explorer.exe")
                .arg(format!("/select,{}", target.display()))
                .spawn()
                .map_err(|e| format!("เปิด Explorer ไม่สำเร็จ: {e}"))?;
        } else {
            Command::new("explorer.exe")
                .arg(target)
                .spawn()
                .map_err(|e| format!("เปิด Explorer ไม่สำเร็จ: {e}"))?;
        }
    }
    Ok(())
}

#[tauri::command]
fn create_folder_cmd(parent_path: String, name: String) -> Result<String, String> {
    create_new_folder(&parent_path, &name)
}

#[tauri::command]
fn create_file_cmd(parent_path: String, name: String) -> Result<String, String> {
    create_new_file(&parent_path, &name)
}

#[tauri::command]
fn create_template_cmd(parent_path: String, name: String, kind: String, target: Option<String>) -> Result<String, String> {
    explorer::create_from_template(Path::new(&parent_path), &name, &kind, target.as_deref())
}

#[tauri::command]
fn rename_item_cmd(path: String, new_name: String) -> Result<String, String> {
    rename_entry(&path, &new_name)
}

#[tauri::command]
async fn paste_items_cmd(
    sources: Vec<String>,
    destination_dir: String,
    is_cut: bool,
    controller: State<'_, Arc<transfers::TransferController>>,
) -> Result<TransferResult, String> {
    transfers::transfer_files(sources, destination_dir, is_cut, false, controller).await
}

#[tauri::command]
async fn move_to_trash(paths: Vec<String>) -> Result<TrashResult, String> {
    if paths.is_empty() {
        return Err("ยังไม่ได้เลือกรายการที่จะลบ".into());
    }
    tauri::async_runtime::spawn_blocking(move || Ok(move_files_to_recycle_bin(&paths)))
        .await
        .map_err(|e| format!("ย้ายลงถังขยะขัดข้อง: {e}"))?
}

#[tauri::command]
async fn search_folder_cmd(
    root_path: String,
    query: String,
    show_hidden: bool,
) -> Result<Vec<FileEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        search_files_recursive(&root_path, &query, show_hidden, 250)
    })
    .await
    .map_err(|e| format!("การค้นหาขัดข้อง: {e}"))?
}

#[tauri::command]
async fn inspect_item_cmd(
    path: String,
    icon_cache: State<'_, Arc<IconCache>>,
) -> Result<ItemPreview, String> {
    let cache = Arc::clone(&icon_cache);
    tauri::async_runtime::spawn_blocking(move || inspect_item_details(&path, Some(&cache)))
        .await
        .map_err(|e| format!("อ่านรายละเอียดไม่สำเร็จ: {e}"))?
}

#[tauri::command]
fn get_rules(paths: State<'_, AppPaths>) -> Vec<CategoryRule> {
    load_rules(&paths.rules_file)
}

#[tauri::command]
fn save_rules(
    rules: Vec<CategoryRule>,
    paths: State<'_, AppPaths>,
) -> Result<Vec<CategoryRule>, String> {
    save_rules_to_disk(&paths.rules_file, &rules)?;
    Ok(load_rules(&paths.rules_file))
}

#[tauri::command]
async fn preview_organize(
    folder_path: String,
    include_others: bool,
    paths: State<'_, AppPaths>,
) -> Result<PreviewReport, String> {
    let rules = load_rules(&paths.rules_file);
    tauri::async_runtime::spawn_blocking(move || {
        preview_folder(Path::new(&folder_path), &rules, include_others)
    })
    .await
    .map_err(|e| format!("งานสแกนขัดข้อง: {e}"))?
}

#[tauri::command]
async fn execute_organize(
    folder_path: String,
    include_others: bool,
    reviewed_items: Vec<organizer::PreviewItem>,
    paths: State<'_, AppPaths>,
) -> Result<BatchRecord, String> {
    let rules = load_rules(&paths.rules_file);
    let history_file = paths.history_file.clone();
    tauri::async_runtime::spawn_blocking(move || {
        organize_reviewed_folder(
            Path::new(&folder_path),
            &rules,
            include_others,
            "manual",
            &history_file,
            Some(&reviewed_items),
        )
    })
    .await
    .map_err(|e| format!("งานจัดระเบียบขัดข้อง: {e}"))?
}

#[tauri::command]
async fn get_history(folder_path: Option<String>, paths: State<'_, AppPaths>) -> Result<Vec<BatchRecord>, String> {
    let history_file = paths.history_file.clone();
    let mut history = tauri::async_runtime::spawn_blocking(move || load_history(&history_file))
        .await.map_err(|e| e.to_string())??;
    if let Some(folder) = folder_path {
        history.retain(|batch| Path::new(&batch.source_folder) == Path::new(&folder));
    }
    Ok(history)
}

#[tauri::command]
async fn undo_organize(batch_id: String, folder_path: Option<String>, paths: State<'_, AppPaths>) -> Result<UndoResult, String> {
    let history_file = paths.history_file.clone();
    tauri::async_runtime::spawn_blocking(move || undo_batch_for_folder(&batch_id, &history_file, folder_path.as_deref().map(Path::new)))
        .await
        .map_err(|e| format!("งานย้อนกลับขัดข้อง: {e}"))?
}

#[tauri::command]
async fn scan_duplicates(
    folder_path: String,
    recursive: bool,
    min_size_kb: u64,
) -> Result<DuplicateReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        scan_duplicates_in_folder(Path::new(&folder_path), recursive, min_size_kb)
    })
    .await
    .map_err(|e| format!("งานค้นหาไฟล์ซ้ำขัดข้อง: {e}"))?
}

#[tauri::command]
async fn recycle_verified_duplicates(groups: Vec<duplicates::DuplicateGroup>) -> Result<TrashResult, String> {
    tauri::async_runtime::spawn_blocking(move || duplicates::recycle_verified_duplicates(&groups))
        .await
        .map_err(|e| format!("Duplicate verification failed: {e}"))
}

#[tauri::command]
fn watcher_status(watcher: State<'_, WatcherController>) -> WatcherStatus {
    watcher.status()
}

#[tauri::command]
fn start_watcher(folder_path: String, paths: State<'_, AppPaths>, watcher: State<'_, WatcherController>, app: tauri::AppHandle) -> Result<WatcherStatus, String> {
    watcher.start(folder_path, false, paths.rules_file.clone(), paths.history_file.clone(), move |batch| {
        if let Err(err) = app.emit("watcher-organized", batch) {
            eprintln!("ส่งสถานะการจัดหมวดหมู่ไม่สำเร็จ: {err}");
        }
    })
}

#[tauri::command]
async fn stop_watcher(app: tauri::AppHandle) -> Result<WatcherStatus, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<WatcherController>().stop())
        .await.map_err(|e| e.to_string())
}

pub fn run() {
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--restore-folder-default")) {
        match folder_default::restore_on_uninstall() {
            Ok(()) => std::process::exit(0),
            Err(e) => { eprintln!("{e}"); std::process::exit(1); }
        }
    }
    let paths = AppPaths::init();
    let mut args = std::env::args_os().skip(1);
    let folder = match args.next() {
        Some(flag) if flag == "--open-folder" => {
            let validated = args.next().and_then(|p| folder_launch::validate(Path::new(&p)));
            if validated.is_none() || args.next().is_some() {
                eprintln!("Invalid folder launch argument");
                std::process::exit(2);
            }
            validated
        }
        _ => None,
    };
    if let Some(ref folder) = folder {
        if let Err(error) = folder_launch::enqueue(&paths.history_file.with_file_name("folder-requests"), folder) {
            eprintln!("Cannot deliver folder request: {error}");
            std::process::exit(3);
        }
    }
    let lock_path = paths.history_file.with_file_name("instance.lock");
    let _instance_lock = match persistence::acquire_instance_lock(&lock_path) {
        Ok(lock) => lock,
        Err(error) => {
            if folder.is_some() { return; }
            eprintln!("{error}");
            #[cfg(windows)]
            unsafe {
                use windows::{core::PCWSTR, Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_OK, MB_ICONWARNING}};
                let msg: Vec<u16> = error.encode_utf16().chain(Some(0)).collect();
                let title: Vec<u16> = "Flux Explorer".encode_utf16().chain(Some(0)).collect();
                let _ = MessageBoxW(None, PCWSTR(msg.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONWARNING);
            }
            return;
        }
    };
    let close_phase = Arc::new(std::sync::atomic::AtomicU8::new(0));
    tauri::Builder::default()
        .manage(paths)
        .manage(Arc::new(IconCache::default()))
        .manage(WatcherController::default())
        .manage(Arc::new(transfers::TransferController::default()))
        .on_window_event(move |window, event| {
            use std::sync::atomic::Ordering;
            if window.label() != "main" { return; }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if close_phase.load(Ordering::Acquire) == 2 { return; }
                api.prevent_close();
                if window.state::<Arc<transfers::TransferController>>().busy() {
                    let _ = window.emit("transfer-close-blocked", ());
                    return;
                }
                if close_phase.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_err() { return; }
                let phase = Arc::clone(&close_phase);
                let window = window.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    window.state::<WatcherController>().stop();
                    phase.store(2, Ordering::Release);
                    if let Err(e) = window.close() {
                        phase.store(0, Ordering::Release);
                        eprintln!("Cannot close window after watcher shutdown: {e}");
                    }
                });
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_explorer_overview,
            folder_launch::take_folder_requests,
            #[cfg(windows)]
            folder_default::folder_default_status,
            #[cfg(windows)]
            folder_default::set_folder_default,
            pin_folder_cmd,
            unpin_folder_cmd,
            get_icons_batch,
            get_thumbnails_batch,
            list_directory,
            open_item,
            open_terminal,
            open_in_native_explorer,
            create_folder_cmd,
            create_file_cmd,
            create_template_cmd,
            rename_item_cmd,
            paste_items_cmd,
            transfers::transfer_files,
            transfers::transfer_status,
            transfers::cancel_transfer,
            native_clipboard::read_file_clipboard,
            native_clipboard::write_file_clipboard,
            move_to_trash,
            search_folder_cmd,
            inspect_item_cmd,
            get_rules,
            save_rules,
            preview_organize,
            execute_organize,
            get_history,
            undo_organize,
            scan_duplicates,
            recycle_verified_duplicates,
            watcher_status,
            start_watcher,
            stop_watcher,
        ])
        .run(tauri::generate_context!())
        .expect("ไม่สามารถเปิดโปรแกรม Flux Explorer ได้");
}
