// Opt-in per-user folder verbs. Never replace explorer.exe or an existing user verb.
use std::{io, path::{Path, PathBuf}};
use serde::Serialize;
use winreg::{RegKey, enums::*};

const VERB: &str = "FluxExplorer.OpenFolder";
const CLASSES: [&str; 2] = ["Directory", "Drive"];
const ROOT: &str = r"Software\Classes";
const INSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Flux Explorer";

#[derive(Serialize)]
pub struct DefaultStatus {
    enabled: bool,
    installed: bool,
    partial: bool,
}

fn absent<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn shell(class: &str) -> String { format!(r"{class}\shell") }
fn key_path(class: &str) -> String { format!(r"{}\{VERB}", shell(class)) }
fn command(exe: &Path) -> io::Result<String> {
    let name = exe.to_str().ok_or_else(|| io::Error::other("Executable path is not valid Unicode"))?;
    if name.contains('"') || name.contains('%') { return Err(io::Error::other("Unsupported executable path")); }
    Ok(format!(r#""{name}" --open-folder "%1\.""#))
}
fn installed(exe: &Path) -> bool {
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(INSTALL) else { return false };
    let Ok(location) = key.get_value::<String, _>("InstallLocation") else { return false };
    let dir = PathBuf::from(location.trim_matches('"'));
    let Ok(expected) = dir.join("FluxExplorer.exe").canonicalize() else { return false };
    exe.canonicalize().is_ok_and(|actual| actual == expected) && dir.join("uninstall.exe").is_file()
}
fn own_verb(root: &RegKey, class: &str, exe: &Path) -> io::Result<bool> {
    let Some(key) = absent(root.open_subkey(key_path(class)))? else { return Ok(false) };
    let owner = absent(key.get_value::<String, _>("FluxOwner"))?;
    let exe_str = exe.to_str().unwrap_or("");
    Ok(owner.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(exe_str)))
}
fn current(root: &RegKey, class: &str) -> io::Result<Option<String>> {
    let Some(k) = absent(root.open_subkey(shell(class)))? else { return Ok(None) };
    absent(k.get_value(""))
}
fn active(root: &RegKey, class: &str, exe: &Path) -> io::Result<bool> {
    if current(root, class)?.as_deref() != Some(VERB) || !own_verb(root, class, exe)? { return Ok(false); }
    let Some(k) = absent(root.open_subkey(format!(r"{}\command", key_path(class))))? else { return Ok(false) };
    Ok(absent(k.get_value::<String, _>(""))?.as_deref() == Some(command(exe)?.as_str()))
}
fn enable(root: &RegKey, exe: &Path) -> io::Result<()> {
    let cmd = command(exe)?;
    // Preflight both classes; never overwrite another per-user default or verb.
    for class in CLASSES {
        if active(root, class, exe)? { continue; }
        if current(root, class)?.is_some() || absent(root.open_subkey(key_path(class)))?.is_some() {
            return Err(io::Error::other("Existing folder association found. Restore it manually before enabling Flux."));
        }
    }
    let mut created = Vec::new();
    let result = (|| {
        for class in CLASSES {
            if active(root, class, exe)? { continue; }
            let (parent, _) = root.create_subkey(shell(class))?;
            let (verb, disposition) = parent.create_subkey(VERB)?;
            if disposition != REG_CREATED_NEW_KEY { return Err(io::Error::other("Folder verb changed concurrently")); }
            created.push(class);
            verb.set_value("FluxOwner", &exe.to_string_lossy().as_ref())?;
            verb.set_value("", &"Open in Flux Explorer")?;
            let (cmd_key, _) = verb.create_subkey("command")?;
            cmd_key.set_value("", &cmd)?;
            if absent(parent.get_raw_value(""))?.is_some() { return Err(io::Error::other("Folder default changed concurrently")); }
            parent.set_value("", &VERB)?;
        }
        Ok(())
    })();
    if result.is_err() {
        for class in created.into_iter().rev() {
            if let Err(e) = disable_one(root, class, exe) { eprintln!("Folder association rollback failed: {e}"); }
        }
    }
    result
}
fn disable_one(root: &RegKey, class: &str, exe: &Path) -> io::Result<()> {
    if !own_verb(root, class, exe)? { return Ok(()); }
    let parent = root.open_subkey_with_flags(shell(class), KEY_READ | KEY_WRITE)?;
    // A later choice made by the user is not ours to undo.
    if absent(parent.get_value::<String, _>(""))?.as_deref() == Some(VERB) {
        parent.delete_value("")?;
    }
    parent.delete_subkey_all(VERB)
}
fn disable(root: &RegKey, exe: &Path) -> io::Result<()> {
    let mut error = None;
    for class in CLASSES {
        if let Err(e) = disable_one(root, class, exe) { error = Some(e); }
    }
    error.map_or(Ok(()), Err)
}
fn status(root: &RegKey, exe: &Path, is_installed: bool) -> io::Result<DefaultStatus> {
    let a = active(root, CLASSES[0], exe)?;
    let b = active(root, CLASSES[1], exe)?;
    let owned = own_verb(root, CLASSES[0], exe)? || own_verb(root, CLASSES[1], exe)?;
    Ok(DefaultStatus { enabled: a && b, installed: is_installed, partial: owned && !(a && b) })
}
fn real_root() -> io::Result<RegKey> {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(ROOT, KEY_READ | KEY_WRITE)
}
fn association_lock() -> Result<std::fs::File, String> {
    let base = dirs::data_local_dir().ok_or("Local app data unavailable")?.join("TidyVault");
    crate::persistence::acquire_instance_lock(&base.join("folder-association.lock"))
}
fn notify() {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None); }
}
#[tauri::command]
pub fn folder_default_status() -> Result<DefaultStatus, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    status(&real_root().map_err(|e| e.to_string())?, &exe, installed(&exe)).map_err(|e| e.to_string())
}
#[tauri::command]
pub fn set_folder_default(enabled: bool) -> Result<DefaultStatus, String> {
    if cfg!(feature = "isolated-test-profile") { return Err("System association changes are disabled in test builds".into()); }
    let _lock = association_lock()?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let root = real_root().map_err(|e| e.to_string())?;
    if enabled {
        if !installed(&exe) { return Err("Install Flux Explorer with its NSIS installer before enabling this option.".into()); }
        // Do not replace a system-wide custom default either.
        let merged = RegKey::predef(HKEY_CLASSES_ROOT);
        for class in CLASSES {
            let value = current(&merged, class).map_err(|e| e.to_string())?;
            if value.as_deref().is_some_and(|v| !["", "none", "open", "explore", VERB].contains(&v)) {
                return Err("A different folder default is already registered. No settings changed.".into());
            }
        }
        enable(&root, &exe).map_err(|e| e.to_string())?;
    } else {
        disable(&root, &exe).map_err(|e| e.to_string())?;
    }
    notify();
    status(&root, &exe, installed(&exe)).map_err(|e| e.to_string())
}
// Called by NSIS before deleting the installed executable, also works when the UI is closed.
pub(crate) fn restore_on_uninstall() -> Result<(), String> {
    set_folder_default(false).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn association_roundtrip_and_conflict_preservation() {
        let parent = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\FluxExplorerAssociationTest-{}-{}", std::process::id(), crate::time_utils::now_nanos());
        let (root, _) = parent.create_subkey(&path).unwrap();
        struct Cleanup<'a>(&'a RegKey, String);
        impl Drop for Cleanup<'_> { fn drop(&mut self) { let _ = self.0.delete_subkey_all(&self.1); } }
        let _cleanup = Cleanup(&parent, path);
        let exe = Path::new(r"C:\Test Folder\FluxExplorer.exe");
        assert_eq!(command(exe).unwrap(), r#""C:\Test Folder\FluxExplorer.exe" --open-folder "%1\.""#);
        enable(&root, exe).unwrap();
        assert!(status(&root, exe, true).unwrap().enabled);
        enable(&root, exe).unwrap();
        let drive = root.open_subkey_with_flags(shell("Drive"), KEY_READ | KEY_WRITE).unwrap();
        drive.set_value("", &"OtherManager").unwrap();
        disable(&root, exe).unwrap();
        assert_eq!(current(&root, "Drive").unwrap().as_deref(), Some("OtherManager"));
        assert!(current(&root, "Directory").unwrap().is_none());
        assert!(enable(&root, exe).is_err());
        assert!(current(&root, "Directory").unwrap().is_none());
        assert_eq!(current(&root, "Drive").unwrap().as_deref(), Some("OtherManager"));
    }
}
