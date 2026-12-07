use serde::Serialize;
use std::{path::Path, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}}, time::Instant};
use crate::explorer::TransferResult;

#[derive(Default)]
pub struct TransferController {
    active: Mutex<Option<Arc<TransferJob>>>,
}

pub struct TransferJob {
    cancelled: AtomicBool,
    total: usize,
    is_cut: bool,
    skip_conflicts: bool,
    completed: AtomicU64,
    current: Mutex<String>,
    file_total: AtomicU64,
    file_bytes: AtomicU64,
    started: Instant,
}

#[derive(Serialize)]
pub struct TransferSnapshot {
    total: usize,
    completed: u64,
    current: String,
    file_total: u64,
    file_bytes: u64,
    cancelled: bool,
    is_cut: bool,
    elapsed_ms: u64,
}

impl TransferJob {
    pub(crate) fn new(total: usize, is_cut: bool, skip_conflicts: bool) -> Self {
        Self { cancelled: AtomicBool::new(false), total, is_cut, skip_conflicts,
            completed: AtomicU64::new(0), current: Mutex::new(String::new()),
            file_total: AtomicU64::new(0), file_bytes: AtomicU64::new(0), started: Instant::now() }
    }
    pub(crate) fn cancelled(&self) -> bool { self.cancelled.load(Ordering::Acquire) }
    pub(crate) fn cancel(&self) { self.cancelled.store(true, Ordering::Release); }
    pub(crate) fn skip_conflicts(&self) -> bool { self.skip_conflicts }
    pub(crate) fn begin(&self, path: &Path) {
        if let Ok(mut name) = self.current.lock() {
            *name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        }
        self.file_total.store(0, Ordering::Relaxed);
        self.file_bytes.store(0, Ordering::Relaxed);
    }
    pub(crate) fn complete(&self) { self.completed.fetch_add(1, Ordering::Relaxed); }
    pub(crate) fn check(&self) -> Result<(), String> {
        if self.cancelled() { Err("Transfer cancelled".into()) } else { Ok(()) }
    }
    fn snapshot(&self) -> TransferSnapshot {
        TransferSnapshot { total: self.total, completed: self.completed.load(Ordering::Relaxed),
            current: self.current.lock().map(|s| s.clone()).unwrap_or_default(),
            file_total: self.file_total.load(Ordering::Relaxed), file_bytes: self.file_bytes.load(Ordering::Relaxed),
            cancelled: self.cancelled(), is_cut: self.is_cut,
            elapsed_ms: self.started.elapsed().as_millis().min(u64::MAX as u128) as u64 }
    }
    pub(crate) fn copy(&self, src: &Path, dst: &Path) -> Result<(), String> {
        self.check()?;
        self.begin(src);
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::{core::PCWSTR, Win32::{Foundation::HANDLE, Storage::FileSystem::{
                CopyFileExW, COPY_FILE_FAIL_IF_EXISTS, LPPROGRESS_ROUTINE_CALLBACK_REASON,
                COPYPROGRESSROUTINE_PROGRESS, PROGRESS_CANCEL, PROGRESS_CONTINUE,
            }}};
            unsafe extern "system" fn progress(total: i64, done: i64, _: i64, _: i64, _: u32,
                _: LPPROGRESS_ROUTINE_CALLBACK_REASON, _: HANDLE, _: HANDLE, data: *const core::ffi::c_void
            ) -> COPYPROGRESSROUTINE_PROGRESS {
                let job = unsafe { &*data.cast::<TransferJob>() };
                job.file_total.store(total.max(0) as u64, Ordering::Relaxed);
                job.file_bytes.store(done.max(0) as u64, Ordering::Relaxed);
                if job.cancelled() { PROGRESS_CANCEL } else { PROGRESS_CONTINUE }
            }
            let a: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
            let b: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
            // CopyFileExW is synchronous; callback cannot outlive self. PROGRESS_CANCEL
            // asks Windows to remove the incomplete file. Never delete a destination manually.
            unsafe { CopyFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), Some(progress),
                Some((self as *const Self).cast()), None, COPY_FILE_FAIL_IF_EXISTS) }
                .map_err(|e| e.to_string())
        }
        #[cfg(not(windows))]
        { crate::file_safety::copy_new(src, dst).map_err(|e| e.to_string()) }
    }
}

struct ActiveGuard {
    controller: Arc<TransferController>,
}
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        if let Ok(mut active) = self.controller.active.lock() { *active = None; }
    }
}

impl TransferController {
    pub fn busy(&self) -> bool { self.active.lock().map(|a| a.is_some()).unwrap_or(true) }
    fn start(self: &Arc<Self>, total: usize, is_cut: bool, skip: bool) -> Result<(Arc<TransferJob>, ActiveGuard), String> {
        if total == 0 || total > 10000 { return Err("Transfer requires 1–10,000 source paths".into()); }
        let mut active = self.active.lock().map_err(|e| e.to_string())?;
        if active.is_some() { return Err("Another file transfer is already running".into()); }
        let job = Arc::new(TransferJob::new(total, is_cut, skip));
        *active = Some(Arc::clone(&job));
        Ok((job, ActiveGuard { controller: Arc::clone(self) }))
    }
}

#[tauri::command]
pub async fn transfer_files(sources: Vec<String>, destination_dir: String, is_cut: bool, skip_conflicts: bool,
    controller: tauri::State<'_, Arc<TransferController>>) -> Result<TransferResult, String> {
    let (job, guard) = controller.inner().start(sources.len(), is_cut, skip_conflicts)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        crate::explorer::paste_transfer_controlled(&sources, &destination_dir, is_cut, Some(&job))
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn transfer_status(controller: tauri::State<'_, Arc<TransferController>>) -> Result<Option<TransferSnapshot>, String> {
    let active = controller.active.lock().map_err(|e| e.to_string())?;
    Ok(active.as_ref().map(|job| job.snapshot()))
}
#[tauri::command]
pub fn cancel_transfer(controller: tauri::State<'_, Arc<TransferController>>) -> Result<bool, String> {
    let active = controller.active.lock().map_err(|e| e.to_string())?;
    if let Some(job) = active.as_ref() { job.cancel(); Ok(true) } else { Ok(false) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_active_batch_and_cancel() {
        let controller = Arc::new(TransferController::default());
        let (job, guard) = controller.start(2, false, true).unwrap();
        assert!(controller.busy());
        assert!(controller.start(1, false, false).is_err());
        job.cancel();
        assert!(job.check().is_err());
        drop(guard);
        assert!(!controller.busy());
    }
    #[test]
    fn cancelled_batch_keeps_sources_and_existing_destinations() {
        let dir = std::env::temp_dir().join(format!("flux-transfer-{}", crate::time_utils::now_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let dest = dir.join("dest");
        std::fs::create_dir(&dest).unwrap();
        let src = dir.join("a.txt");
        std::fs::write(&src, b"source").unwrap();
        std::fs::write(dest.join("a.txt"), b"existing").unwrap();
        let paths = vec![src.to_string_lossy().into_owned()];
        let job = TransferJob::new(1, false, true);
        let result = crate::explorer::paste_transfer_controlled(&paths, dest.to_str().unwrap(), false, Some(&job)).unwrap();
        assert_eq!(result.processed_count, 0);
        assert_eq!(result.skipped_count, 1);
        job.cancel();
        let result = crate::explorer::paste_transfer_controlled(&paths, dest.to_str().unwrap(), true, Some(&job)).unwrap();
        assert!(result.cancelled);
        assert_eq!(std::fs::read(&src).unwrap(), b"source");
        assert_eq!(std::fs::read(dest.join("a.txt")).unwrap(), b"existing");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
