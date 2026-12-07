use std::{fs::{self, File, OpenOptions}, io::{self, Write}, path::Path, sync::atomic::{AtomicU64, Ordering}};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let seq = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(".flux-{}-{}-{seq}.tmp", std::process::id(), crate::time_utils::now_nanos()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&temp, path));
    if result.is_err() { let _ = fs::remove_file(&temp); }
    result
}

pub(crate) fn acquire_instance_lock(path: &Path) -> Result<File, String> {
    if let Some(parent) = path.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).map_err(|e| e.to_string())?;
    file.try_lock().map_err(|e| format!("Another Flux Explorer instance may be running, or the data folder is inaccessible: {e}"))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replaces_json_without_leaving_temp_file() {
        let dir = std::env::temp_dir().join(format!("flux-atomic-{}-{}", std::process::id(), crate::time_utils::now_nanos()));
        let path = dir.join("state.json");
        atomic_write(&path, b"old").unwrap();
        atomic_write(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn instance_lock_rejects_second_handle() {
        let dir = std::env::temp_dir().join(format!("flux-lock-{}-{}", std::process::id(), crate::time_utils::now_nanos()));
        let path = dir.join("instance.lock");
        let first = acquire_instance_lock(&path).unwrap();
        assert!(acquire_instance_lock(&path).is_err());
        drop(first);
        drop(acquire_instance_lock(&path).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }
}
