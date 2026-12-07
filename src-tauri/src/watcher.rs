use crate::organizer::{organize_folder, BatchRecord};
use crate::rules::load_rules;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatcherStatus {
    pub active: bool,
    pub watched_folder: Option<String>,
    pub include_others: bool,
    pub auto_organized_files: usize,
}

struct WatcherSession {
    watched_folder: String,
    include_others: bool,
    stop_signal: Arc<(Mutex<bool>, Condvar)>,
    organized_counter: Arc<AtomicUsize>,
    join_handle: Option<JoinHandle<()>>,
}

impl WatcherSession {
    fn stop_and_cleanup(&mut self) {
        {
            if let Ok(mut stopped) = self.stop_signal.0.lock() {
                *stopped = true;
                self.stop_signal.1.notify_all();
            }
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

pub struct WatcherController {
    inner: Mutex<Option<WatcherSession>>,
}

impl Default for WatcherController {
    fn default() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }
}

impl WatcherController {
    pub fn status(&self) -> WatcherStatus {
        let guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => {
                return WatcherStatus {
                    active: false,
                    watched_folder: None,
                    include_others: false,
                    auto_organized_files: 0,
                }
            }
        };

        match guard.as_ref() {
            Some(session) if session.join_handle.as_ref().is_some_and(|h| !h.is_finished()) => WatcherStatus {
                active: true,
                watched_folder: Some(session.watched_folder.clone()),
                include_others: session.include_others,
                auto_organized_files: session.organized_counter.load(Ordering::Relaxed),
            },
            _ => WatcherStatus {
                active: false,
                watched_folder: None,
                include_others: false,
                auto_organized_files: 0,
            },
        }
    }

    pub fn stop(&self) -> WatcherStatus {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(mut session) = guard.take() {
                session.stop_and_cleanup();
            }
        }
        self.status()
    }

    pub fn start(
        &self,
        folder_path: String,
        include_others: bool,
        rules_file: PathBuf,
        history_file: PathBuf,
        on_batch: impl Fn(&BatchRecord) + Send + 'static,
    ) -> Result<WatcherStatus, String> {
        let target = PathBuf::from(&folder_path);
        if !target.exists() || !target.is_dir() {
            return Err(format!("ไม่พบโฟลเดอร์สำหรับเฝ้าดู: {folder_path}"));
        }

        let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
        if guard.as_ref().is_some_and(|session| session.join_handle.as_ref().is_some_and(|h| h.is_finished())) {
            if let Some(mut session) = guard.take() { session.stop_and_cleanup(); }
        }
        if guard.is_some() {
            return Err("หยุดการเฝ้าดูเดิมก่อนเริ่มครั้งใหม่".into());
        }

        let stop_signal = Arc::new((Mutex::new(false), Condvar::new()));
        let signal_clone = Arc::clone(&stop_signal);
        let organized_counter = Arc::new(AtomicUsize::new(0));
        let counter_clone = Arc::clone(&organized_counter);
        let folder_for_thread = target.clone();

        let handle = thread::spawn(move || {
            let (lock, cvar) = &*signal_clone;
            loop {
                if lock.lock().map_or(true, |stopped| *stopped) { break; }
                // เช็กรอบแรกและทุก ๆ 3 วินาที แต่ตื่นและหยุดทันทีหากผู้ใช้กดปิด
                let rules = load_rules(&rules_file);
                if Path::new(&folder_for_thread).is_dir() {
                    match organize_folder(
                        &folder_for_thread,
                        &rules,
                        include_others,
                        "watcher",
                        &history_file,
                    ) {
                        Ok(batch) if batch.moved_count > 0 => {
                            counter_clone.fetch_add(batch.moved_count, Ordering::Relaxed);
                            on_batch(&batch);
                        }
                        Ok(_) => {}
                        Err(error) => {
                            eprintln!("Watcher stopped: {error}");
                            break;
                        }
                    }
                }

                let guard = match lock.lock() {
                    Ok(g) => g,
                    Err(_) => break,
                };
                if *guard {
                    break;
                }
                let wait_res = cvar.wait_timeout(guard, Duration::from_secs(3));
                match wait_res {
                    Ok((g, _)) if *g => break,
                    Err(_) => break,
                    _ => {}
                }
            }
        });

        *guard = Some(WatcherSession {
            watched_folder: folder_path,
            include_others,
            stop_signal,
            organized_counter,
            join_handle: Some(handle),
        });

        drop(guard);
        Ok(self.status())
    }
}

impl Drop for WatcherController {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(mut session) = guard.take() {
                session.stop_and_cleanup();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::mpsc};

    #[test]
    fn watches_one_folder_and_stops() {
        let root = std::env::temp_dir().join(format!("tidy_watch_{}", crate::time_utils::now_nanos()));
        fs::create_dir(&root).unwrap();
        let controller = WatcherController::default();
        let folder = root.to_str().unwrap().to_owned();
        let rules = root.join("state/rules.json");
        let history = root.join("state/history.json");
        fs::write(root.join("test.pdf"), b"watch").unwrap();
        let (tx, rx) = mpsc::channel();
        let status = controller.start(folder.clone(), false, rules.clone(), history.clone(), move |b| {
            tx.send(b.moved_count).unwrap();
        }).unwrap();
        assert_eq!(status.watched_folder.as_ref(), Some(&folder));
        assert!(controller.start(folder, false, rules, history, |_| {}).is_err());
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), 1);
        assert_eq!(fs::read(root.join("Documents/test.pdf")).unwrap(), b"watch");
        assert!(!controller.stop().active);
        assert!(!controller.status().active);
        fs::remove_dir_all(root).unwrap();
    }
}
