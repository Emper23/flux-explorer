use crate::file_safety::validate_name;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryRule {
    pub id: String,
    pub label: String,
    pub folder_name: String,
    pub extensions: Vec<String>,
    pub enabled: bool,
}

pub fn default_rules() -> Vec<CategoryRule> {
    vec![
        CategoryRule {
            id: "images".into(),
            label: "รูปภาพ".into(),
            folder_name: "Images".into(),
            extensions: vec![
                "jpg", "jpeg", "png", "gif", "webp", "svg", "bmp", "ico", "heic", "tiff", "psd",
                "avif",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            enabled: true,
        },
        CategoryRule {
            id: "documents".into(),
            label: "เอกสาร".into(),
            folder_name: "Documents".into(),
            extensions: vec![
                "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "csv", "rtf",
                "odt", "epub",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            enabled: true,
        },
        CategoryRule {
            id: "archives".into(),
            label: "ไฟล์บีบอัด".into(),
            folder_name: "Archives".into(),
            extensions: vec!["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "iso"]
                .into_iter()
                .map(String::from)
                .collect(),
            enabled: true,
        },
        CategoryRule {
            id: "videos".into(),
            label: "วิดีโอ".into(),
            folder_name: "Videos".into(),
            extensions: vec!["mp4", "mkv", "mov", "avi", "webm", "wmv", "flv", "m4v"]
                .into_iter()
                .map(String::from)
                .collect(),
            enabled: true,
        },
        CategoryRule {
            id: "audio".into(),
            label: "เสียงและดนตรี".into(),
            folder_name: "Audio".into(),
            extensions: vec!["mp3", "wav", "flac", "m4a", "ogg", "aac", "wma"]
                .into_iter()
                .map(String::from)
                .collect(),
            enabled: true,
        },
        CategoryRule {
            id: "installers".into(),
            label: "ตัวติดตั้งโปรแกรม".into(),
            folder_name: "Installers".into(),
            extensions: vec!["exe", "msi", "msix", "appx"]
                .into_iter()
                .map(String::from)
                .collect(),
            enabled: true,
        },
        CategoryRule {
            id: "code".into(),
            label: "โค้ดและข้อมูล".into(),
            folder_name: "Code".into(),
            extensions: vec![
                "rs", "py", "js", "ts", "html", "css", "json", "xml", "yaml", "yml", "sql", "toml",
                "ini",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            enabled: true,
        },
    ]
}

pub fn load_rules(rules_file: &Path) -> Vec<CategoryRule> {
    if let Ok(raw) = fs::read_to_string(rules_file) {
        if let Ok(parsed) = serde_json::from_str::<Vec<CategoryRule>>(&raw) {
            if !parsed.is_empty() {
                return parsed;
            }
        }
    }
    default_rules()
}

pub(crate) fn validate_rules(rules: &[CategoryRule]) -> Result<(), String> {
    for rule in rules {
        let validated = validate_name(&rule.folder_name)?;
        if validated != rule.folder_name {
            return Err(format!("Invalid category folder: {}", rule.folder_name));
        }
    }
    Ok(())
}

pub fn save_rules_to_disk(rules_file: &Path, rules: &[CategoryRule]) -> Result<(), String> {
    validate_rules(rules)?;
    if let Some(parent) = rules_file.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("สร้างโฟลเดอร์ตั้งค่าไม่สำเร็จ: {e}"))?;
    }
    let json = serde_json::to_string_pretty(rules)
        .map_err(|e| format!("แปลงข้อมูลตั้งค่าไม่สำเร็จ: {e}"))?;
    crate::persistence::atomic_write(rules_file, json.as_bytes()).map_err(|e| format!("บันทึกไฟล์ตั้งค่าไม่สำเร็จ: {e}"))
}

/// ตรวจข้ามไฟล์ที่กำลังดาวน์โหลดค้างไว้ หรือไฟล์ระบบของ Windows/Office
pub fn is_temporary_or_system_file(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    if lower.starts_with("~$")
        || lower.starts_with('.')
        || lower == "desktop.ini"
        || lower == "thumbs.db"
    {
        return true;
    }

    let temp_exts = [
        ".crdownload",
        ".part",
        ".tmp",
        ".download",
        ".partial",
        ".opdownload",
    ];
    temp_exts.iter().any(|ext| lower.ends_with(ext))
}

pub fn match_category<'a>(
    extension: &str,
    rules: &'a [CategoryRule],
) -> Option<&'a CategoryRule> {
    let ext_lower = extension.trim_start_matches('.').to_ascii_lowercase();
    if ext_lower.is_empty() {
        return None;
    }
    rules
        .iter()
        .find(|r| r.enabled && r.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext_lower)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_category_path_traversal() {
        let mut rules = default_rules();
        rules[0].folder_name = "../outside".into();
        assert!(validate_rules(&rules).is_err());
        rules[0].folder_name = "C:\\outside".into();
        assert!(validate_rules(&rules).is_err());
        assert!(validate_rules(&default_rules()).is_ok());
    }

    #[test]
    fn skips_temp_and_system_files() {
        assert!(is_temporary_or_system_file("video.mp4.crdownload"));
        assert!(is_temporary_or_system_file("~$report.docx"));
        assert!(is_temporary_or_system_file("desktop.ini"));
        assert!(!is_temporary_or_system_file("invoice_2026.pdf"));
    }

    #[test]
    fn matches_expected_category() {
        let rules = default_rules();
        let matched = match_category("PDF", &rules).expect("should match documents");
        assert_eq!(matched.id, "documents");
        assert_eq!(matched.folder_name, "Documents");
    }
}
