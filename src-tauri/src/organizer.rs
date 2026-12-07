use crate::rules::{is_temporary_or_system_file, match_category, validate_rules, CategoryRule};
use crate::file_safety::{is_link_or_reparse_dir, rename_no_replace};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use std::sync::Mutex;

static ORGANIZER_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewItem {
    pub file_name: String,
    pub extension: String,
    pub size_bytes: u64,
    pub category_id: String,
    pub category_label: String,
    pub target_folder: String,
    pub source_path: String,
    pub destination_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategorySummary {
    pub category_id: String,
    pub category_label: String,
    pub folder_name: String,
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewReport {
    pub folder_path: String,
    pub total_files: usize,
    pub total_bytes: u64,
    pub skipped_temp_files: usize,
    pub categories: Vec<CategorySummary>,
    pub items: Vec<PreviewItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoveRecord {
    #[serde(default)]
    pub restored: bool,
    pub original_path: String,
    pub moved_path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub category_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchRecord {
    pub batch_id: String,
    pub timestamp: String,
    pub source_folder: String,
    pub mode: String,
    pub moved_count: usize,
    pub skipped_locked: usize,
    pub total_bytes: u64,
    pub undone: bool,
    pub moves: Vec<MoveRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoResult {
    pub batch_id: String,
    pub restored_count: usize,
    pub failed_files: Vec<String>,
}

/// หาชื่อไฟล์ปลายทางที่ไม่ทับไฟล์เดิม เช่น report (1).pdf
pub fn resolve_unique_destination(dest_dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dest_dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }

    let path_obj = Path::new(file_name);
    let stem = path_obj
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name);
    let ext = path_obj.extension().and_then(|e| e.to_str());

    for index in 1..10_000 {
        let next_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({index}).{e}"),
            _ => format!("{stem} ({index})"),
        };
        let next_candidate = dest_dir.join(next_name);
        if !next_candidate.exists() {
            return next_candidate;
        }
    }

    dest_dir.join(format!("{stem}_{}", crate::time_utils::now_millis()))
}

fn move_file_safe(src: &Path, dst: &Path) -> Result<(), String> {
    rename_no_replace(src, dst).map_err(|e| format!("ย้ายไฟล์ไม่สำเร็จ: {e}"))
}

/// ตรวจสอบเบื้องต้นว่าไฟล์ไม่ได้ถูกโปรแกรมอื่นล็อกเขียนค้างอยู่
fn is_file_ready(path: &Path, require_settled_age: bool) -> bool {
    if require_settled_age {
        if let Ok(meta) = fs::metadata(path) {
            if let Ok(modified) = meta.modified() {
                if let Ok(age) = SystemTime::now().duration_since(modified) {
                    if age < Duration::from_secs(2) {
                        return false;
                    }
                }
            }
        }
    }

    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1 | 4); // อนุญาตอ่านและย้าย แต่ไม่แชร์กับผู้เขียน
    }
    options.open(path).is_ok()
}

pub fn preview_folder(
    folder: &Path,
    rules: &[CategoryRule],
    include_others: bool,
) -> Result<PreviewReport, String> {
    validate_rules(rules)?;
    if !folder.exists() || !folder.is_dir() {
        return Err(format!("ไม่พบโฟลเดอร์ที่ระบุ: {}", folder.display()));
    }

    let entries =
        fs::read_dir(folder).map_err(|e| format!("ไม่สามารถอ่านโฟลเดอร์ได้: {e}"))?;

    let mut items = Vec::new();
    let mut summary_map: BTreeMap<String, CategorySummary> = BTreeMap::new();
    let mut skipped_temp_files = 0usize;
    let mut total_bytes = 0u64;

    for entry_res in entries {
        let entry = match entry_res {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if !meta.is_file() || is_link_or_reparse_dir(&meta) {
            continue;
        }

        let file_name = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) => name.to_string(),
            None => continue,
        };

        if is_temporary_or_system_file(&file_name) {
            skipped_temp_files += 1;
            continue;
        }

        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let (cat_id, cat_label, target_folder) = match match_category(&extension, rules) {
            Some(rule) => (
                rule.id.clone(),
                rule.label.clone(),
                rule.folder_name.clone(),
            ),
            None if include_others => (
                "others".to_string(),
                "อื่น ๆ".to_string(),
                "Others".to_string(),
            ),
            None => continue,
        };

        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let dest_dir = folder.join(&target_folder);
        let dest_path = resolve_unique_destination(&dest_dir, &file_name);

        total_bytes += size_bytes;

        let summary = summary_map
            .entry(cat_id.clone())
            .or_insert_with(|| CategorySummary {
                category_id: cat_id.clone(),
                category_label: cat_label.clone(),
                folder_name: target_folder.clone(),
                file_count: 0,
                total_bytes: 0,
            });
        summary.file_count += 1;
        summary.total_bytes += size_bytes;

        items.push(PreviewItem {
            file_name,
            extension,
            size_bytes,
            category_id: cat_id,
            category_label: cat_label,
            target_folder,
            source_path: path.to_string_lossy().into_owned(),
            destination_path: dest_path.to_string_lossy().into_owned(),
        });
    }

    items.sort_by(|a, b| {
        a.target_folder
            .cmp(&b.target_folder)
            .then_with(|| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()))
    });

    let mut categories: Vec<CategorySummary> = summary_map.into_values().collect();
    categories.sort_by(|a, b| b.file_count.cmp(&a.file_count));

    Ok(PreviewReport {
        folder_path: folder.to_string_lossy().into_owned(),
        total_files: items.len(),
        total_bytes,
        skipped_temp_files,
        categories,
        items,
    })
}

pub fn load_history(history_file: &Path) -> Result<Vec<BatchRecord>, String> {
    let _guard = ORGANIZER_LOCK.lock().map_err(|e| e.to_string())?;
    let history = read_history(history_file)?;
    check_pending(history_file, &history)?;
    Ok(history)
}

fn read_history(history_file: &Path) -> Result<Vec<BatchRecord>, String> {
    match fs::read_to_string(history_file) {
        Ok(raw) => serde_json::from_str(&raw).map_err(|e| format!("History is damaged; original preserved: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Cannot read history: {e}")),
    }
}

#[derive(Serialize, Deserialize)]
struct PendingMove {
    batch_id: String,
    undo: bool,
    source: String,
    destination: String,
}

fn pending_path(history_file: &Path) -> PathBuf {
    history_file.with_extension("pending.json")
}

fn clear_pending(history_file: &Path) -> Result<(), String> {
    fs::remove_file(pending_path(history_file)).map_err(|e| format!("Cannot clear pending move: {e}"))
}

fn check_pending(history_file: &Path, history: &[BatchRecord]) -> Result<(), String> {
    let path = pending_path(history_file);
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Cannot read move journal: {e}")),
    };
    let pending: PendingMove = serde_json::from_str(&raw).map_err(|e| format!("Move journal is damaged; preserved: {e}"))?;
    let committed = history.iter().any(|b| b.batch_id == pending.batch_id &&
        b.moves.iter().any(|m| if pending.undo {
            m.moved_path == pending.source && m.restored
        } else {
            m.original_path == pending.source && m.moved_path == pending.destination
        }));
    if committed {
        return clear_pending(history_file);
    }
    // Paths alone cannot prove identity after a crash. Do not move/delete anything automatically.
    Err(format!("Unresolved move; organization and undo paused. Review journal {} ({} -> {})", path.display(), pending.source, pending.destination))
}

fn begin_move(history_file: &Path, batch_id: &str, undo: bool, source: &Path, destination: &Path) -> Result<(), String> {
    let pending = PendingMove {
        batch_id: batch_id.to_owned(), undo,
        source: source.to_string_lossy().into_owned(),
        destination: destination.to_string_lossy().into_owned(),
    };
    let data = serde_json::to_vec_pretty(&pending).map_err(|e| e.to_string())?;
    crate::persistence::atomic_write(&pending_path(history_file), &data).map_err(|e| format!("Cannot write move journal; operation not started: {e}"))
}

fn save_history(history_file: &Path, history: &[BatchRecord]) -> Result<(), String> {
    if let Some(parent) = history_file.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("สร้างโฟลเดอร์ประวัติไม่สำเร็จ: {e}"))?;
    }
    let json = serde_json::to_string_pretty(history)
        .map_err(|e| format!("แปลงประวัติไม่สำเร็จ: {e}"))?;
    crate::persistence::atomic_write(history_file, json.as_bytes()).map_err(|e| format!("บันทึกไฟล์ประวัติไม่สำเร็จ: {e}"))
}

pub fn organize_folder(
    folder: &Path,
    rules: &[CategoryRule],
    include_others: bool,
    mode: &str,
    history_file: &Path,
) -> Result<BatchRecord, String> {
    organize_reviewed_folder(folder, rules, include_others, mode, history_file, None)
}

pub fn organize_reviewed_folder(
    folder: &Path,
    rules: &[CategoryRule],
    include_others: bool,
    mode: &str,
    history_file: &Path,
    reviewed: Option<&[PreviewItem]>,
) -> Result<BatchRecord, String> {
    let _guard = ORGANIZER_LOCK.lock().map_err(|e| e.to_string())?;
    let mut history = read_history(history_file)?;
    check_pending(history_file, &history)?;
    let preview = preview_folder(folder, rules, include_others)?;
    let require_settled = mode == "watcher";
    let now = SystemTime::now();
    let mut batch = BatchRecord {
        batch_id: format!("batch_{}", crate::time_utils::now_nanos()),
        timestamp: crate::time_utils::format_local(now, "%Y-%m-%d %H:%M:%S"),
        source_folder: folder.to_string_lossy().into_owned(),
        mode: mode.to_string(),
        moved_count: 0, skipped_locked: 0, total_bytes: 0, undone: false, moves: Vec::new(),
    };

    let approved = reviewed.map(|items| items.iter().map(|i| (i.source_path.as_str(), i)).collect::<std::collections::HashMap<_, _>>());
    for item in &preview.items {
        if approved.as_ref().is_some_and(|map| !map.get(item.source_path.as_str()).is_some_and(|old|
            old.size_bytes == item.size_bytes && old.target_folder == item.target_folder)) {
            batch.skipped_locked += 1;
            continue;
        }
        let src_path = Path::new(&item.source_path);
        if !fs::symlink_metadata(src_path).is_ok_and(|m| m.is_file() && !is_link_or_reparse_dir(&m) && m.len() == item.size_bytes) {
            batch.skipped_locked += 1;
            continue;
        }

        if !is_file_ready(src_path, require_settled) {
            batch.skipped_locked += 1;
            continue;
        }

        let dest_dir = folder.join(&item.target_folder);
        // Never follow a category directory junction outside the selected folder.
        match fs::symlink_metadata(&dest_dir) {
            Ok(meta) if !meta.is_dir() || is_link_or_reparse_dir(&meta) => {
                batch.skipped_locked += 1;
                continue;
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if fs::create_dir(&dest_dir).is_err() {
                    batch.skipped_locked += 1;
                    continue;
                }
            }
            Err(_) => {
                batch.skipped_locked += 1;
                continue;
            }
        }

        let final_dest = resolve_unique_destination(&dest_dir, &item.file_name);
        begin_move(history_file, &batch.batch_id, false, src_path, &final_dest)?;
        if move_file_safe(src_path, &final_dest).is_ok() {
            batch.total_bytes = batch.total_bytes.saturating_add(item.size_bytes);
            batch.moves.push(MoveRecord {
                restored: false,
                original_path: item.source_path.clone(),
                moved_path: final_dest.to_string_lossy().into_owned(),
                file_name: item.file_name.clone(),
                size_bytes: item.size_bytes,
                category_label: item.category_label.clone(),
            });
            batch.moved_count = batch.moves.len();
            if history.first().is_some_and(|b| b.batch_id == batch.batch_id) {
                history[0] = batch.clone();
            } else {
                history.insert(0, batch.clone());
            }
            save_history(history_file, &history)?;
        } else {
            batch.skipped_locked += 1;
        }
        clear_pending(history_file)?;
    }

    if batch.moved_count > 0 {
        history[0] = batch.clone();
        save_history(history_file, &history)?;
    }
    Ok(batch)
}

pub fn undo_batch(batch_id: &str, history_file: &Path) -> Result<UndoResult, String> {
    undo_batch_for_folder(batch_id, history_file, None)
}

pub fn undo_batch_for_folder(batch_id: &str, history_file: &Path, folder: Option<&Path>) -> Result<UndoResult, String> {
    let _guard = ORGANIZER_LOCK.lock().map_err(|e| e.to_string())?;
    let mut history = read_history(history_file)?;
    check_pending(history_file, &history)?;
    let record_index = history.iter().position(|b| b.batch_id == batch_id)
        .ok_or_else(|| format!("ไม่พบประวัติการทำงานรหัส {batch_id}"))?;
    let record = history[record_index].clone();

    if record.undone {
        return Err("รายการนี้ถูกย้อนกลับไปแล้ว".into());
    }
    if folder.is_some_and(|p| p != Path::new(&record.source_folder)) {
        return Err("ประวัติการจัดหมวดหมู่เป็นของโฟลเดอร์อื่น".into());
    }

    let mut restored_count = 0usize;
    let mut failed_files = Vec::new();
    for (index, mv) in record.moves.iter().enumerate().rev().filter(|(_, mv)| !mv.restored) {
        let current_path = Path::new(&mv.moved_path);
        let original_path = Path::new(&mv.original_path);

        if !current_path.exists() {
            failed_files.push(format!("{} (ไม่พบไฟล์ที่ย้ายไป)", mv.file_name));
            continue;
        }

        let restore_target = if original_path.exists() {
            let orig_dir = original_path
                .parent()
                .unwrap_or_else(|| Path::new(&record.source_folder));
            resolve_unique_destination(orig_dir, &mv.file_name)
        } else {
            original_path.to_path_buf()
        };

        // Refuse changed/reparse paths and do not recreate a missing original directory.
        let root = Path::new(&record.source_folder);
        let safe = fs::symlink_metadata(current_path).is_ok_and(|m| m.is_file() && !is_link_or_reparse_dir(&m))
            && original_path.parent() == Some(root)
            && current_path.parent().and_then(Path::parent) == Some(root)
            && fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && !is_link_or_reparse_dir(&m))
            && current_path.parent().is_some_and(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !is_link_or_reparse_dir(&m)));
        if !safe {
            failed_files.push(format!("{} (unsafe or missing original directory)", mv.file_name));
            continue;
        }
        begin_move(history_file, batch_id, true, current_path, &restore_target)?;
        match move_file_safe(current_path, &restore_target) {
            Ok(()) => {
                history[record_index].moves[index].restored = true;
                history[record_index].undone = history[record_index].moves.iter().all(|m| m.restored);
                restored_count += 1;
                save_history(history_file, &history)?;
            }
            Err(e) => failed_files.push(format!("{} ({e})", mv.file_name)),
        }
        clear_pending(history_file)?;
    }
    // Leave empty category folders alone: they may predate this batch.

    Ok(UndoResult {
        batch_id: batch_id.to_string(),
        restored_count,
        failed_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::default_rules;

    #[test]
    fn interrupted_move_blocks_further_mutations() {
        let root = std::env::temp_dir().join(format!("flux_journal_{}", crate::time_utils::now_nanos()));
        fs::create_dir(&root).unwrap();
        let history = root.join("state/history.json");
        let source = root.join("a.pdf");
        let destination = root.join("Documents/a.pdf");
        fs::write(&source, b"data").unwrap();
        begin_move(&history, "unfinished", false, &source, &destination).unwrap();
        assert!(organize_folder(&root, &default_rules(), false, "manual", &history).is_err());
        assert!(load_history(&history).is_err());
        assert_eq!(fs::read(&source).unwrap(), b"data");
        assert!(pending_path(&history).exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reviewed_plan_does_not_move_new_arrivals() {
        let root = std::env::temp_dir().join(format!("flux_preview_{}", crate::time_utils::now_nanos()));
        fs::create_dir(&root).unwrap();
        let history = root.join("state/history.json");
        fs::write(root.join("reviewed.pdf"), b"data").unwrap();
        let rules = default_rules();
        let preview = preview_folder(&root, &rules, false).unwrap();
        fs::write(root.join("new.pdf"), b"new").unwrap();
        let batch = organize_reviewed_folder(&root, &rules, false, "manual", &history, Some(&preview.items)).unwrap();
        assert_eq!(batch.moved_count, 1);
        assert!(root.join("new.pdf").exists());
        assert!(root.join("Documents/reviewed.pdf").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn organize_collision_and_undo_roundtrip() {
        let temp_root = std::env::temp_dir().join(format!(
            "tidyvault_org_test_{}",
            crate::time_utils::now_nanos()
        ));
        fs::create_dir_all(&temp_root).unwrap();
        let history_file = temp_root.join("state").join("history.json");

        // สร้างไฟล์จำลองและสร้างไฟล์ชื่อซ้ำไว้ใน Images ล่วงหน้า
        fs::create_dir_all(temp_root.join("Images")).unwrap();
        fs::write(temp_root.join("Images").join("photo.png"), b"existing").unwrap();
        fs::write(temp_root.join("photo.png"), b"new_photo_bytes").unwrap();
        fs::write(temp_root.join("notes.pdf"), b"pdf_content").unwrap();
        let notes = temp_root.join("notes.pdf");
        let original_permissions = notes.metadata().unwrap().permissions();
        let mut readonly = original_permissions.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&notes, readonly).unwrap();
        fs::write(temp_root.join("movie.mp4.crdownload"), b"incomplete").unwrap();

        let rules = default_rules();
        let preview = preview_folder(&temp_root, &rules, false).unwrap();
        assert_eq!(preview.total_files, 2);
        assert_eq!(preview.skipped_temp_files, 1);

        let batch = organize_folder(&temp_root, &rules, false, "manual", &history_file).unwrap();
        assert_eq!(batch.moved_count, 2);
        assert!(temp_root.join("Images").join("photo (1).png").exists());
        assert!(temp_root.join("Documents").join("notes.pdf").exists());
        assert!(temp_root.join("movie.mp4.crdownload").exists());

        let undo = undo_batch(&batch.batch_id, &history_file).unwrap();
        assert_eq!(undo.restored_count, 2);
        assert!(temp_root.join("photo.png").exists());
        assert!(temp_root.join("notes.pdf").exists());
        assert!(notes.metadata().unwrap().permissions().readonly());
        fs::set_permissions(notes, original_permissions).unwrap();
        assert!(temp_root.join("Documents").is_dir());

        let _ = fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn partial_undo_retries_only_pending_files() {
        let root = std::env::temp_dir().join(format!("tidy_retry_{}", crate::time_utils::now_nanos()));
        fs::create_dir(&root).unwrap();
        let history = root.join("state/history.json");
        fs::write(root.join("one.pdf"), b"one").unwrap();
        fs::write(root.join("two.pdf"), b"two").unwrap();
        let batch = organize_folder(&root, &default_rules(), false, "manual", &history).unwrap();
        assert!(undo_batch_for_folder(&batch.batch_id, &history, Some(&root.join("Documents"))).is_err());
        assert!(root.join("Documents/one.pdf").exists());
        fs::rename(root.join("Documents/two.pdf"), root.join("hold")).unwrap();
        let first = undo_batch(&batch.batch_id, &history).unwrap();
        assert_eq!((first.restored_count, first.failed_files.len()), (1, 1));
        assert!(!load_history(&history).unwrap()[0].undone);
        fs::create_dir_all(root.join("Documents")).unwrap();
        fs::write(root.join("Documents/one.pdf"), b"new content").unwrap();
        fs::rename(root.join("hold"), root.join("Documents/two.pdf")).unwrap();
        let retry = undo_batch(&batch.batch_id, &history).unwrap();
        assert_eq!((retry.restored_count, retry.failed_files.len()), (1, 0));
        assert_eq!(fs::read(root.join("two.pdf")).unwrap(), b"two");
        assert_eq!(fs::read(root.join("Documents/one.pdf")).unwrap(), b"new content");
        assert!(load_history(&history).unwrap()[0].undone);
        fs::remove_dir_all(root).unwrap();
    }
}
