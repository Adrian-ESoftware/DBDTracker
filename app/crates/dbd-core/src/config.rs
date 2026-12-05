use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserConfig {
    #[serde(default = "default_corner")]
    pub overlay_corner: String,
    #[serde(default = "default_opacity")]
    pub overlay_opacity: u32,
    #[serde(default = "default_size")]
    pub overlay_size: u32,
    #[serde(default)]
    pub map_check_enabled: bool,
    #[serde(default = "default_lang")]
    pub map_check_language: String,
    #[serde(default = "default_shortcut_toggle")]
    pub shortcut_toggle_overlay: String,
    #[serde(default = "default_shortcut_clicks")]
    pub shortcut_toggle_clicks: String,
    #[serde(default = "default_shortcut_close_map")]
    pub shortcut_close_map: String,
    #[serde(default = "default_true")]
    pub always_on_top: bool,
    #[serde(default)]
    pub start_with_system: bool,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default = "default_true")]
    pub hibernate_when_hidden: bool,
    #[serde(default = "default_interval_sec")]
    pub collector_interval_sec: u64,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub community_opt_in: bool,
    #[serde(default)]
    pub community_pending_email: Option<String>,
    #[serde(default)]
    pub last_synced_match_count: Option<u64>,
    #[serde(default)]
    pub user_email: Option<String>,
    #[serde(default)]
    pub auth_store: Option<Value>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default = "default_lang")]
    pub wiki_language: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn default_corner() -> String {
    "top-right".to_string()
}
fn default_opacity() -> u32 {
    70
}
fn default_size() -> u32 {
    350
}
fn default_lang() -> String {
    "pt-br".to_string()
}
fn default_shortcut_toggle() -> String {
    "CommandOrControl+Shift+F".to_string()
}
fn default_shortcut_clicks() -> String {
    "CommandOrControl+Shift+X".to_string()
}
fn default_shortcut_close_map() -> String {
    "Backspace".to_string()
}
fn default_true() -> bool {
    true
}
fn default_interval_sec() -> u64 {
    15
}
fn default_theme() -> String {
    "blood".to_string()
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            overlay_corner: default_corner(),
            overlay_opacity: default_opacity(),
            overlay_size: default_size(),
            map_check_enabled: false,
            map_check_language: default_lang(),
            shortcut_toggle_overlay: default_shortcut_toggle(),
            shortcut_toggle_clicks: default_shortcut_clicks(),
            shortcut_close_map: default_shortcut_close_map(),
            always_on_top: true,
            start_with_system: false,
            start_minimized: false,
            hibernate_when_hidden: true,
            collector_interval_sec: default_interval_sec(),
            theme: default_theme(),
            community_opt_in: false,
            community_pending_email: None,
            last_synced_match_count: None,
            user_email: None,
            auth_store: None,
            provider: None,
            wiki_language: default_lang(),
            extra: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OverlaySettingsUpdate {
    pub overlay_corner: Option<String>,
    pub overlay_opacity: Option<u32>,
    pub overlay_size: Option<u32>,
    pub map_check_enabled: Option<bool>,
    pub map_check_language: Option<String>,
    pub shortcut_toggle_overlay: Option<String>,
    pub shortcut_toggle_clicks: Option<String>,
    pub shortcut_close_map: Option<String>,
    pub always_on_top: Option<bool>,
    pub start_with_system: Option<bool>,
    pub start_minimized: Option<bool>,
    pub hibernate_when_hidden: Option<bool>,
    pub collector_interval_sec: Option<u64>,
    pub theme: Option<String>,
    pub provider: Option<String>,
    pub wiki_language: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSettings {
    pub overlay_corner: String,
    pub overlay_opacity: u32,
    pub overlay_size: u32,
    pub map_check_enabled: bool,
    pub map_check_language: String,
    pub shortcut_toggle_overlay: String,
    pub shortcut_toggle_clicks: String,
    pub shortcut_close_map: String,
    pub always_on_top: bool,
    pub start_with_system: bool,
    pub start_minimized: bool,
    pub hibernate_when_hidden: bool,
    pub collector_interval_sec: u64,
    pub theme: String,
    pub community_opt_in: bool,
    pub user_email: Option<String>,
    pub provider: String,
    pub wiki_language: String,
}

impl From<&UserConfig> for PublicSettings {
    fn from(c: &UserConfig) -> Self {
        Self {
            overlay_corner: c.overlay_corner.clone(),
            overlay_opacity: c.overlay_opacity,
            overlay_size: c.overlay_size,
            map_check_enabled: c.map_check_enabled,
            map_check_language: c.map_check_language.clone(),
            shortcut_toggle_overlay: c.shortcut_toggle_overlay.clone(),
            shortcut_toggle_clicks: c.shortcut_toggle_clicks.clone(),
            shortcut_close_map: c.shortcut_close_map.clone(),
            always_on_top: c.always_on_top,
            start_with_system: c.start_with_system,
            start_minimized: c.start_minimized,
            hibernate_when_hidden: c.hibernate_when_hidden,
            collector_interval_sec: c.collector_interval_sec.clamp(5, 300),
            theme: c.theme.clone(),
            community_opt_in: c.community_opt_in,
            user_email: c.user_email.clone(),
            provider: c.provider.clone().unwrap_or_else(|| "steam".to_string()),
            wiki_language: c.wiki_language.clone(),
        }
    }
}

impl UserConfig {
    pub fn load(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        match fs::read_to_string(path) {
            Ok(content) => serde_json::from_str::<UserConfig>(&content).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn apply_update(&mut self, upd: OverlaySettingsUpdate) {
        if let Some(v) = upd.overlay_corner {
            self.overlay_corner = v;
        }
        if let Some(v) = upd.overlay_opacity {
            self.overlay_opacity = v.clamp(10, 100);
        }
        if let Some(v) = upd.overlay_size {
            self.overlay_size = v.clamp(200, 600);
        }
        if let Some(v) = upd.map_check_language {
            self.map_check_language = v;
        }
        if let Some(v) = upd.shortcut_toggle_overlay {
            self.shortcut_toggle_overlay = v;
        }
        if let Some(v) = upd.shortcut_toggle_clicks {
            self.shortcut_toggle_clicks = v;
        }
        if let Some(v) = upd.shortcut_close_map {
            self.shortcut_close_map = v;
        }
        if let Some(v) = upd.always_on_top {
            self.always_on_top = v;
        }
        if let Some(v) = upd.start_with_system {
            self.start_with_system = v;
        }
        if let Some(v) = upd.start_minimized {
            self.start_minimized = v;
        }
        if let Some(v) = upd.hibernate_when_hidden {
            self.hibernate_when_hidden = v;
        }
        if let Some(v) = upd.collector_interval_sec {
            self.collector_interval_sec = v.clamp(5, 300);
        }
        if let Some(v) = upd.theme {
            self.theme = v;
        }
        if let Some(v) = upd.provider {
            self.provider = Some(v);
        }
        if let Some(v) = upd.wiki_language {
            self.wiki_language = v;
        }
        // WIP: keep map_check_enabled false until full map catalog is shipped
        if let Some(v) = upd.map_check_enabled {
            let _ = v;
            self.map_check_enabled = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_unknown_fields_on_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("config.json");
        fs::write(
            &cfg_path,
            r#"{"theme":"ocean","customLegacyKey":42,"collectorIntervalSec":30}"#,
        )
        .unwrap();

        let mut cfg = UserConfig::load(&cfg_path);
        assert_eq!(cfg.theme, "ocean");
        assert_eq!(cfg.collector_interval_sec, 30);
        assert_eq!(cfg.extra.get("customLegacyKey"), Some(&Value::from(42)));

        cfg.apply_update(OverlaySettingsUpdate {
            theme: Some("forest".into()),
            ..Default::default()
        });
        cfg.save(&cfg_path).unwrap();

        let reloaded = UserConfig::load(&cfg_path);
        assert_eq!(reloaded.theme, "forest");
        assert_eq!(
            reloaded.extra.get("customLegacyKey"),
            Some(&Value::from(42))
        );
    }
}
