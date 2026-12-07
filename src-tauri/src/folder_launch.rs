use std::{fs, io, path::{Path, PathBuf}, time::{Duration, SystemTime}};
const MAX_PENDING: usize = 32;
const MAX_REQUEST_BYTES: u64 = 65536;

// Only ordinary absolute local drive paths, never a command line or a shell namespace.
pub(crate) fn validate(raw: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(raw.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))) { return None; }
    }
    if !raw.is_absolute() { return None; }
    let path = raw.canonicalize().ok()?;
    if !path.is_dir() { return None; }
    let value = crate::explorer::clean_windows_path(&path);
    if value.is_empty() || value.len() as u64 > MAX_REQUEST_BYTES { return None; }
    Some(value)
}

fn pending(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    match fs::read_dir(dir) {
        Ok(entries) => {
            for entry in entries.take(128) {
                let entry = entry?;
                let ty = entry.file_type()?;
                let path = entry.path();
                if ty.is_file() && !ty.is_symlink() &&
                    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("folder-") && n.ends_with(".json")) {
                    paths.push(path);
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {},
        Err(e) => return Err(e),
    }
    paths.sort();
    Ok(paths)
}
pub(crate) fn enqueue(dir: &Path, folder: &str) -> io::Result<()> {
    if pending(dir)?.len() >= MAX_PENDING { return Err(io::Error::other("Folder request queue is full")); }
    let path = dir.join(format!("folder-{}-{}.json", crate::time_utils::now_nanos(), std::process::id()));
    let data = serde_json::to_vec(folder).map_err(io::Error::other)?;
    if data.len() as u64 > MAX_REQUEST_BYTES { return Err(io::Error::other("Folder path is too long")); }
    crate::persistence::atomic_write(&path, &data)
}
pub(crate) fn drain(dir: &Path) -> io::Result<Vec<String>> {
    let mut result = Vec::new();
    for path in pending(dir)?.into_iter().take(8) {
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.file_type().is_symlink() { continue; }
        let expired = meta.modified().ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|age| age > Duration::from_secs(120));
        let folder = if expired || meta.len() > MAX_REQUEST_BYTES { None } else {
            use std::io::Read;
            let mut data = Vec::new();
            fs::File::open(&path)?.take(MAX_REQUEST_BYTES + 1).read_to_end(&mut data)?;
            if data.len() as u64 > MAX_REQUEST_BYTES { None } else {
                serde_json::from_slice::<String>(&data).ok().and_then(|raw| validate(Path::new(&raw)))
            }
        };
        fs::remove_file(&path)?;
        if let Some(folder) = folder { result.push(folder); }
    }
    Ok(result)
}

#[tauri::command]
pub async fn take_folder_requests(paths: tauri::State<'_, crate::AppPaths>, app: tauri::AppHandle) -> Result<Vec<String>, String> {
    use tauri::Manager;
    let dir = paths.history_file.with_file_name("folder-requests");
    let folders = tauri::async_runtime::spawn_blocking(move || drain(&dir)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    if !folders.is_empty() {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
    Ok(folders)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_requests_roundtrip_and_reject_nonfolders() {
        let root = std::env::temp_dir().join(format!("flux-folder-{}-{}", std::process::id(), crate::time_utils::now_nanos()));
        fs::create_dir_all(&root).unwrap();
        let queue = root.join("queue");
        let folder = root.join("unicode \u{0e44}\u{0e17}\u{0e22} folder");
        fs::create_dir(&folder).unwrap();
        let target = validate(&folder).unwrap();
        assert!(validate(Path::new("relative")).is_none());
        let file = root.join("file.txt"); fs::write(&file, b"x").unwrap();
        assert!(validate(&file).is_none());
        enqueue(&queue, &target).unwrap();
        assert_eq!(drain(&queue).unwrap(), vec![target]);
        assert!(drain(&queue).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }
}
