use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub model_path: Option<String>,
    pub language: Option<String>,
    pub gpu: bool,
    pub hotkey: Option<String>,
    pub screen_tracking: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            model_path: None,
            language: None,
            gpu: false,
            hotkey: None,
            screen_tracking: true,
        }
    }
}

pub fn config_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("layzee");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("layzee");
    }
    PathBuf::from(".layzee")
}

pub fn load_settings() -> AppSettings {
    let dir = config_dir();
    for name in ["settings.json", "settings.bak"] {
        let path = dir.join(name);
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<AppSettings>(&raw) {
                return parsed;
            }
        }
    }
    AppSettings::default()
}

fn set_mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder pengaturan: {e}"))?;
    set_mode(&dir, 0o700);
    let primary = dir.join("settings.json");
    let backup = dir.join("settings.bak");
    let temp = dir.join("settings.json.tmp");
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Gagal menyusun pengaturan: {e}"))?;
    if primary.is_file() {
        let _ = fs::copy(&primary, &backup);
        set_mode(&backup, 0o600);
    }
    fs::write(&temp, json.as_bytes()).map_err(|e| format!("Gagal menulis pengaturan: {e}"))?;
    set_mode(&temp, 0o600);
    fs::rename(&temp, &primary).map_err(|e| format!("Gagal menyimpan pengaturan: {e}"))
}
