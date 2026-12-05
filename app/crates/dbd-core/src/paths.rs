use std::env;
use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "dbd-tracker-overlay";

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> anyhow::Result<Self> {
        let data_dir = resolve_data_dir()?;
        std::fs::create_dir_all(&data_dir)?;
        Ok(Self { data_dir })
    }

    pub fn from_dir(dir: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let data_dir = dir.into();
        std::fs::create_dir_all(&data_dir)?;
        Ok(Self { data_dir })
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("dbd_tracker.sqlite3")
    }

    pub fn config_path(&self) -> PathBuf {
        self.data_dir.join("config.json")
    }

    pub fn community_session_path(&self) -> PathBuf {
        self.data_dir.join("community-session.json")
    }

    pub fn wiki_cache_path(&self) -> PathBuf {
        self.data_dir.join("dbd-wiki-cache.json")
    }

    pub fn image_cache_dir(&self) -> PathBuf {
        self.data_dir.join("image-cache")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir.join("backups")
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
}

pub fn resolve_data_dir() -> anyhow::Result<PathBuf> {
    if let Ok(override_dir) = env::var("DBD_TRACKER_DATA_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = env::var("APPDATA") {
            return Ok(PathBuf::from(appdata).join(APP_DIR_NAME));
        }
        if let Ok(home) = env::var("USERPROFILE") {
            return Ok(PathBuf::from(home).join("AppData").join("Roaming").join(APP_DIR_NAME));
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = env::var("HOME") {
            return Ok(PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join(APP_DIR_NAME));
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
            let trimmed = xdg.trim();
            if !trimmed.is_empty() {
                return Ok(PathBuf::from(trimmed).join(APP_DIR_NAME));
            }
        }
        if let Ok(home) = env::var("HOME") {
            return Ok(PathBuf::from(home).join(".config").join(APP_DIR_NAME));
        }
    }

    anyhow::bail!("Não foi possível resolver o diretório de dados do usuário")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_from_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_dir(tmp.path()).unwrap();
        assert_eq!(paths.db_path(), tmp.path().join("dbd_tracker.sqlite3"));
        assert_eq!(paths.config_path(), tmp.path().join("config.json"));
        assert_eq!(
            paths.community_session_path(),
            tmp.path().join("community-session.json")
        );
    }
}
