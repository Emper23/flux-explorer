use crate::rules::is_temporary_or_system_file;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

const PARTIAL_CHUNK_SIZE: usize = 4096;
const PARTIAL_THRESHOLD_BYTES: u64 = 16_384;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateFileEntry {
    pub path: String,
    pub file_name: String,
    pub parent_dir: String,
    pub modified_display: String,
    pub is_oldest: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub hash_short: String,
    pub full_hash: String,
    pub size_bytes: u64,
    pub wasted_bytes: u64,
    pub files: Vec<DuplicateFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateReport {
    pub folder_path: String,
    pub scanned_files: usize,
    pub duplicate_groups_count: usize,
    pub duplicate_files_count: usize,
    pub reclaimable_bytes: u64,
    pub duration_ms: u128,
    pub groups: Vec<DuplicateGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrashResult {
    pub trashed_count: usize,
    pub reclaimed_bytes: u64,
    pub errors: Vec<String>,
}

#[derive(Clone)]
struct CandidateFile {
    path: PathBuf,
    size_bytes: u64,
    modified: SystemTime,
}

fn should_skip_dir(dir_name: &str) -> bool {
    let lower = dir_name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        ".git"
            | "node_modules"
            | "target"
            | "$recycle.bin"
            | "system volume information"
            | ".vscode"
            | "__pycache__"
    )
}

fn collect_files(
    dir: &Path,
    recursive: bool,
    min_bytes: u64,
    out: &mut Vec<CandidateFile>,
) {
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return,
    };

    for entry_res in entries {
        let entry = match entry_res {
            Ok(e) => e,
            Err(_) => continue,
        };

        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };

        // Skip symlinks and Windows directory junctions.
        let meta = match fs::symlink_metadata(entry.path()) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if crate::file_safety::is_link_or_reparse_dir(&meta) {
            continue;
        }

        let path = entry.path();
        if file_type.is_dir() {
            if recursive {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !should_skip_dir(name) {
                        collect_files(&path, true, min_bytes, out);
                    }
                }
            }
            continue;
        }

        if !file_type.is_file() {
            continue;
        }

        if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
            if is_temporary_or_system_file(fname) {
                continue;
            }
        }

        if let Ok(meta) = entry.metadata() {
            let len = meta.len();
            if len >= min_bytes {
                let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                out.push(CandidateFile {
                    path,
                    size_bytes: len,
                    modified,
                });
            }
        }
    }
}

/// สุ่มตรวจหัวไฟล์ 4KB + ท้ายไฟล์ 4KB สำหรับไฟล์ขนาดใหญ่ เพื่อตัดไฟล์ที่ไม่ซ้ำออกอย่างรวดเร็ว
fn compute_partial_hash(path: &Path, size: u64) -> Option<[u8; 32]> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; PARTIAL_CHUNK_SIZE];

    let head_n = file.read(&mut buf).ok()?;
    hasher.update(&buf[..head_n]);

    if size > PARTIAL_CHUNK_SIZE as u64 {
        let tail_offset = size.saturating_sub(PARTIAL_CHUNK_SIZE as u64);
        file.seek(SeekFrom::Start(tail_offset)).ok()?;
        let tail_n = file.read(&mut buf).ok()?;
        hasher.update(&buf[..tail_n]);
    }

    Some(hasher.finalize().into())
}

fn compute_full_sha256(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 65_536];

    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }

    let digest = hasher.finalize();
    Some(digest.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn scan_duplicates_in_folder(
    folder: &Path,
    recursive: bool,
    min_size_kb: u64,
) -> Result<DuplicateReport, String> {
    if !folder.exists() || !folder.is_dir() {
        return Err(format!("ไม่พบโฟลเดอร์ที่ระบุ: {}", folder.display()));
    }

    let started = Instant::now();
    let zone = jiff::tz::TimeZone::system();
    let min_bytes = min_size_kb.saturating_mul(1024);

    let mut all_files = Vec::new();
    collect_files(folder, recursive, min_bytes, &mut all_files);
    let scanned_files = all_files.len();

    // ด่านที่ 1: จัดกลุ่มตามขนาดไฟล์เป๊ะ ๆ (ตัดไฟล์ขนาดไม่ซ้ำออกได้ทันทีโดยไม่ต้องอ่านเนื้อไฟล์)
    let mut by_size: HashMap<u64, Vec<CandidateFile>> = HashMap::new();
    for item in all_files {
        by_size.entry(item.size_bytes).or_default().push(item);
    }

    let mut groups = Vec::new();
    let mut reclaimable_bytes = 0u64;
    let mut duplicate_files_count = 0usize;

    for (size, candidates) in by_size {
        if candidates.len() < 2 {
            continue;
        }

        // ด่านที่ 2: ถ้าไฟล์ใหญ่กว่า 16KB ให้เช็ก Partial Hash หัว-ท้ายก่อน
        let filtered_batches: Vec<Vec<CandidateFile>> = if size > PARTIAL_THRESHOLD_BYTES {
            let mut by_partial: HashMap<[u8; 32], Vec<CandidateFile>> = HashMap::new();
            for c in candidates {
                if let Some(ph) = compute_partial_hash(&c.path, size) {
                    by_partial.entry(ph).or_default().push(c);
                }
            }
            by_partial
                .into_values()
                .filter(|v| v.len() >= 2)
                .collect()
        } else {
            vec![candidates]
        };

        // ด่านที่ 3: คำนวณ SHA-256 เต็มไฟล์เพื่อยืนยันว่าข้อมูลเหมือนกันทุกไบต์ 100%
        for batch in filtered_batches {
            let mut by_full_hash: HashMap<String, Vec<CandidateFile>> = HashMap::new();
            for c in batch {
                if let Some(full_hash) = compute_full_sha256(&c.path) {
                    by_full_hash.entry(full_hash).or_default().push(c);
                }
            }

            for (full_hash, mut exact_matches) in by_full_hash {
                if exact_matches.len() < 2 {
                    continue;
                }

                // เรียงไฟล์ที่สร้าง/แก้ไขเก่าที่สุดขึ้นก่อน เพื่อให้เก็บต้นฉบับไว้ได้ง่าย
                exact_matches.sort_by(|a, b| {
                    a.modified
                        .cmp(&b.modified)
                        .then_with(|| a.path.cmp(&b.path))
                });

                let copies_count = exact_matches.len() - 1;
                let wasted = size.saturating_mul(copies_count as u64);
                reclaimable_bytes = reclaimable_bytes.saturating_add(wasted);
                duplicate_files_count += copies_count;

                let files: Vec<DuplicateFileEntry> = exact_matches
                    .into_iter()
                    .enumerate()
                    .map(|(idx, f)| {
                        let file_name = f
                            .path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("unknown")
                            .to_string();
                        let parent_dir = f
                            .path
                            .parent()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default();

                        DuplicateFileEntry {
                            path: f.path.to_string_lossy().into_owned(),
                            file_name,
                            parent_dir,
                            modified_display: crate::time_utils::format_in_zone(f.modified, zone.clone(), "%Y-%m-%d %H:%M"),
                            is_oldest: idx == 0,
                        }
                    })
                    .collect();

                let hash_short = full_hash.chars().take(12).collect();
                groups.push(DuplicateGroup {
                    hash_short,
                    full_hash,
                    size_bytes: size,
                    wasted_bytes: wasted,
                    files,
                });
            }
        }
    }

    // เรียงกลุ่มที่กินพื้นที่สูญเปล่ามากที่สุดขึ้นก่อน
    groups.sort_by(|a, b| b.wasted_bytes.cmp(&a.wasted_bytes));

    Ok(DuplicateReport {
        folder_path: folder.to_string_lossy().into_owned(),
        scanned_files,
        duplicate_groups_count: groups.len(),
        duplicate_files_count,
        reclaimable_bytes,
        duration_ms: started.elapsed().as_millis(),
        groups,
    })
}

// Revalidate the reviewed group immediately before recycling each copy.
// A read-only scan is separated from the mutation so stale results are rejected.
pub fn recycle_verified_duplicates(groups: &[DuplicateGroup]) -> TrashResult {
    let mut result = TrashResult { trashed_count: 0, reclaimed_bytes: 0, errors: Vec::new() };
    for group in groups {
        let keepers: Vec<_> = group.files.iter().filter(|f| f.is_oldest).collect();
        if keepers.len() != 1 {
            result.errors.push("Invalid duplicate group: exactly one keeper required".into());
            continue;
        }
        let keeper = Path::new(&keepers[0].path);
        for copy in group.files.iter().filter(|f| !f.is_oldest) {
            let candidate = Path::new(&copy.path);
            if !matches_reviewed_file(keeper, group) || !matches_reviewed_file(candidate, group) ||
                fs::canonicalize(keeper).ok() == fs::canonicalize(candidate).ok() {
                result.errors.push(format!("{}: duplicate changed, missing or unsafe; not recycled", copy.path));
                continue;
            }
            let one = move_files_to_recycle_bin(std::slice::from_ref(&copy.path));
            result.trashed_count += one.trashed_count;
            result.reclaimed_bytes = result.reclaimed_bytes.saturating_add(one.reclaimed_bytes);
            result.errors.extend(one.errors);
        }
    }
    result
}

fn matches_reviewed_file(path: &Path, group: &DuplicateGroup) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else { return false; };
    meta.is_file() && !crate::file_safety::is_link_or_reparse_dir(&meta)
        && meta.len() == group.size_bytes
        && compute_full_sha256(path).is_some_and(|hash| hash == group.full_hash)
        && fs::canonicalize(path).is_ok()
}

pub fn move_files_to_recycle_bin(paths: &[String]) -> TrashResult {
    let mut trashed_count = 0usize;
    let mut reclaimed_bytes = 0u64;
    let mut errors = Vec::new();

    for raw_path in paths {
        let p = Path::new(raw_path);
        if !p.exists() {
            errors.push(format!("{raw_path}: ไม่พบไฟล์"));
            continue;
        }
        let size = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        match trash::delete(p) {
            Ok(()) => {
                trashed_count += 1;
                reclaimed_bytes = reclaimed_bytes.saturating_add(size);
            }
            Err(e) => {
                errors.push(format!("{raw_path}: ย้ายลงถังขยะไม่สำเร็จ ({e})"));
            }
        }
    }

    TrashResult {
        trashed_count,
        reclaimed_bytes,
        errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_duplicate_is_not_recycled() {
        let dir = std::env::temp_dir().join(format!("flux_stale_dup_{}", crate::time_utils::now_nanos()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a.txt"), b"same").unwrap();
        fs::write(dir.join("b.txt"), b"same").unwrap();
        let report = scan_duplicates_in_folder(&dir, false, 0).unwrap();
        let copy = report.groups[0].files.iter().find(|f| !f.is_oldest).unwrap();
        fs::write(&copy.path, b"diff").unwrap();
        let result = recycle_verified_duplicates(&report.groups);
        assert_eq!(result.trashed_count, 0);
        assert_eq!(result.errors.len(), 1);
        assert_eq!(fs::read(&copy.path).unwrap(), b"diff");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detects_exact_duplicates_and_ignores_unique_files() {
        let temp_root = std::env::temp_dir().join(format!(
            "tidyvault_dup_test_{}",
            crate::time_utils::now_nanos()
        ));
        let sub = temp_root.join("sub");
        fs::create_dir_all(&sub).unwrap();

        let payload_dup = vec![42u8; 24_000]; // ทดสอบผ่านทั้งด่าน Partial Hash (>16KB) และ Full SHA-256
        let mut payload_diff_tail = vec![42u8; 24_000];
        payload_diff_tail[23_999] = 99;

        fs::write(temp_root.join("original.bin"), &payload_dup).unwrap();
        fs::write(sub.join("copy_1.bin"), &payload_dup).unwrap();
        fs::write(sub.join("same_size_but_different.bin"), &payload_diff_tail).unwrap();
        fs::write(temp_root.join("unique.txt"), b"hello world").unwrap();

        let report = scan_duplicates_in_folder(&temp_root, true, 0).unwrap();
        assert_eq!(report.scanned_files, 4);
        assert_eq!(report.duplicate_groups_count, 1);
        assert_eq!(report.duplicate_files_count, 1);
        assert_eq!(report.reclaimable_bytes, 24_000);
        assert_eq!(report.groups[0].files.len(), 2);

        fs::write(temp_root.join("empty-a.txt"), []).unwrap();
        fs::write(sub.join("empty-b.txt"), []).unwrap();
        let with_empty = scan_duplicates_in_folder(&temp_root, true, 0).unwrap();
        assert_eq!(with_empty.duplicate_groups_count, 2);
        assert_eq!(with_empty.groups[1].size_bytes, 0);
        assert_eq!(with_empty.reclaimable_bytes, report.reclaimable_bytes);
        assert_eq!(scan_duplicates_in_folder(&temp_root, true, 1).unwrap().duplicate_groups_count, 1);

        let _ = fs::remove_dir_all(&temp_root);
    }
}
