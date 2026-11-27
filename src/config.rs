use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const MIN_THREADS: u8 = 1;
pub const MAX_THREADS: u8 = 16;
pub const PORTABLE_FLAG_FILENAME: &str = "portable.flag";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageMode {
    Portable,
    Installed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    En,
    Ru,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DownloadEngine {
    #[default]
    Native,
    Aria2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CheckInterval {
    Hours12,
    #[default]
    Hours24,
    Weekly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language: Language,
    pub theme: ThemeMode,
    pub include_defender: bool,
    pub include_drivers: bool,
    pub include_optional_preview: bool,
    pub download_engine: DownloadEngine,
    pub download_threads: u8,
    pub speed_limit_mb_s: u32,
    pub proxy_url: String,
    pub cache_dir: String,
    pub auto_delete_cache_after_install: bool,
    pub warn_on_metered_connection: bool,
    pub create_restore_point: bool,
    pub auto_reboot_after_install: bool,
    pub minimize_to_tray: bool,
    pub background_check_enabled: bool,
    pub background_check_interval: CheckInterval,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: Language::En,
            theme: ThemeMode::System,
            include_defender: true,
            include_drivers: true,
            include_optional_preview: false,
            download_engine: DownloadEngine::Native,
            download_threads: 8,
            speed_limit_mb_s: 0,
            proxy_url: String::new(),
            cache_dir: String::new(),
            auto_delete_cache_after_install: true,
            warn_on_metered_connection: true,
            create_restore_point: false,
            auto_reboot_after_install: false,
            minimize_to_tray: false,
            background_check_enabled: false,
            background_check_interval: CheckInterval::Hours24,
        }
    }
}

impl AppConfig {
    /// Loads `config.toml` from the resolved data directory, falling back to defaults on
    /// missing or malformed files and returning an optional diagnostic warning.
    pub fn load() -> (Self, PathBuf, Option<String>) {
        let data_dir = resolve_data_dir();
        let config_path = data_dir.join("config.toml");

        if !config_path.exists() {
            return (Self::default(), data_dir, None);
        }

        match fs::read_to_string(&config_path) {
            Ok(raw) => match toml::from_str::<Self>(&raw) {
                Ok(mut cfg) => {
                    cfg.clamp();
                    (cfg, data_dir, None)
                }
                Err(err) => (
                    Self::default(),
                    data_dir,
                    Some(format!(
                        "Failed to parse config.toml ({err}); falling back to defaults."
                    )),
                ),
            },
            Err(err) => (
                Self::default(),
                data_dir,
                Some(format!(
                    "Failed to read config.toml ({err}); falling back to defaults."
                )),
            ),
        }
    }

    pub fn clamp(&mut self) {
        self.download_threads = self.download_threads.clamp(MIN_THREADS, MAX_THREADS);
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(data_dir)
            .map_err(|err| format!("Failed to create config directory: {err}"))?;

        let mut normalized = self.clone();
        normalized.clamp();

        let serialized = toml::to_string_pretty(&normalized)
            .map_err(|err| format!("Failed to serialize configuration: {err}"))?;

        let config_path = data_dir.join("config.toml");
        let mut file = fs::File::create(&config_path)
            .map_err(|err| format!("Failed to write {}: {err}", config_path.display()))?;
        file.write_all(serialized.as_bytes())
            .map_err(|err| format!("Failed to write {}: {err}", config_path.display()))?;
        file.sync_all()
            .map_err(|err| format!("Failed to flush {}: {err}", config_path.display()))
    }

    pub fn effective_cache_dir(&self, data_dir: &Path) -> PathBuf {
        let trimmed = self.cache_dir.trim();
        if trimmed.is_empty() {
            data_dir.join("cache")
        } else {
            PathBuf::from(trimmed)
        }
    }

    /// Returns a TOML representation safe for public bug reports (redacting proxy credentials).
    pub fn sanitized_toml(&self) -> String {
        let mut sanitized = self.clone();
        sanitized.clamp();
        if !sanitized.proxy_url.trim().is_empty() {
            sanitized.proxy_url = sanitize_url(sanitized.proxy_url.trim());
        }
        toml::to_string_pretty(&sanitized)
            .unwrap_or_else(|err| format!("# Serialization failed: {err}"))
    }
}

/// Resolves the storage directory and active mode:
/// - **Portable mode:** If `portable.flag` exists next to the executable (and the folder is writable),
///   stores `config.toml`, `fastwu.log`, and cache in the executable's directory.
/// - **Installed mode:** Otherwise, stores data in `%LOCALAPPDATA%\FastWU\` (created automatically).
pub fn resolve_storage_location(
    exe_dir: Option<&Path>,
    local_app_data: Option<&Path>,
    fallback_temp_dir: &Path,
) -> (PathBuf, StorageMode) {
    if let Some(dir) = exe_dir {
        if dir.join(PORTABLE_FLAG_FILENAME).is_file() && is_dir_writable(dir) {
            return (dir.to_path_buf(), StorageMode::Portable);
        }
    }

    if let Some(base) = local_app_data {
        let installed_dir = base.join("FastWU");
        if fs::create_dir_all(&installed_dir).is_ok() && is_dir_writable(&installed_dir) {
            return (installed_dir, StorageMode::Installed);
        }
    }

    let temp_fallback = fallback_temp_dir.join("FastWU");
    let _ = fs::create_dir_all(&temp_fallback);
    (temp_fallback, StorageMode::Installed)
}

pub fn resolve_data_dir_with_mode() -> (PathBuf, StorageMode) {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    resolve_storage_location(
        exe_dir.as_deref(),
        local_app_data.as_deref(),
        &std::env::temp_dir(),
    )
}

pub fn resolve_data_dir() -> PathBuf {
    resolve_data_dir_with_mode().0
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".fastwu_write_probe_{}", std::process::id()));
    match fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Strips `username:password@` credentials from any URL authority segment.
pub fn sanitize_url(url: &str) -> String {
    let Some(scheme_pos) = url.find("://") else {
        return url.to_string();
    };
    let auth_start = scheme_pos + 3;
    let rest = &url[auth_start..];
    let auth_end_rel = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end_rel];

    if let Some(at_rel) = authority.rfind('@') {
        let mut out = String::with_capacity(url.len());
        out.push_str(&url[..auth_start]);
        out.push_str("***@");
        out.push_str(&rest[at_rel + 1..]);
        out
    } else {
        url.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_url_strips_userinfo() {
        assert_eq!(
            sanitize_url("http://alice:s3cr3t@proxy.local:8080/path"),
            "http://***@proxy.local:8080/path"
        );
        assert_eq!(
            sanitize_url("socks5://user:p@ss@127.0.0.1:1080"),
            "socks5://***@127.0.0.1:1080"
        );
        assert_eq!(
            sanitize_url("http://proxy.local:8080"),
            "http://proxy.local:8080"
        );
    }

    #[test]
    fn config_defaults_match_manual_first_spec() {
        let cfg = AppConfig::default();
        assert!(!cfg.background_check_enabled);
        assert!(cfg.warn_on_metered_connection);
        assert_eq!(cfg.download_threads, 8);
        assert_eq!(cfg.theme, ThemeMode::System);
        assert_eq!(cfg.language, Language::En);
    }

    fn unique_test_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "fastwu_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn resolve_storage_portable_mode_uses_exe_dir() {
        let root = unique_test_dir("portable");
        let exe_dir = root.join("app");
        let local_app_data = root.join("localappdata");
        let temp_dir = root.join("temp");
        fs::create_dir_all(&exe_dir).unwrap();
        fs::create_dir_all(&local_app_data).unwrap();
        fs::write(exe_dir.join(PORTABLE_FLAG_FILENAME), b"").unwrap();

        let (data_dir, mode) =
            resolve_storage_location(Some(&exe_dir), Some(&local_app_data), &temp_dir);

        assert_eq!(mode, StorageMode::Portable);
        assert_eq!(data_dir, exe_dir);
        assert_eq!(data_dir.join("config.toml"), exe_dir.join("config.toml"));
        assert_eq!(data_dir.join("fastwu.log"), exe_dir.join("fastwu.log"));
        assert_eq!(
            AppConfig::default().effective_cache_dir(&data_dir),
            exe_dir.join("cache")
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_storage_installed_mode_uses_localappdata_and_creates_dir() {
        let root = unique_test_dir("installed");
        let exe_dir = root.join("program_files");
        let local_app_data = root.join("localappdata");
        let temp_dir = root.join("temp");
        fs::create_dir_all(&exe_dir).unwrap();
        fs::create_dir_all(&local_app_data).unwrap();

        let (data_dir, mode) =
            resolve_storage_location(Some(&exe_dir), Some(&local_app_data), &temp_dir);

        let expected = local_app_data.join("FastWU");
        assert_eq!(mode, StorageMode::Installed);
        assert_eq!(data_dir, expected);
        assert!(data_dir.is_dir());
        assert_eq!(data_dir.join("config.toml"), expected.join("config.toml"));
        assert_eq!(data_dir.join("fastwu.log"), expected.join("fastwu.log"));
        assert_eq!(
            AppConfig::default().effective_cache_dir(&data_dir),
            expected.join("cache")
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_storage_ignores_portable_flag_directory() {
        let root = unique_test_dir("flag_dir");
        let exe_dir = root.join("app");
        let local_app_data = root.join("localappdata");
        let temp_dir = root.join("temp");
        fs::create_dir_all(exe_dir.join(PORTABLE_FLAG_FILENAME)).unwrap();
        fs::create_dir_all(&local_app_data).unwrap();

        let (data_dir, mode) =
            resolve_storage_location(Some(&exe_dir), Some(&local_app_data), &temp_dir);

        assert_eq!(mode, StorageMode::Installed);
        assert_eq!(data_dir, local_app_data.join("FastWU"));

        let _ = fs::remove_dir_all(&root);
    }
}
