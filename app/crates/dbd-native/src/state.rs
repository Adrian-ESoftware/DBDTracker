use dbd_collector::{BhvrApiClient, CollectorStatus};
use dbd_community::{CommunityClient, CommunityStatus};
use dbd_core::{AppPaths, Database, ImageCache, UserConfig};
use dbd_wiki::WikiCatalog;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;
use tokio::sync::{broadcast, mpsc, Mutex, Notify, RwLock};

#[derive(Debug, Clone)]
pub enum UiAction {
    ToggleUi,
    ShowUi,
    HideUi,
    ToggleCompact,
    CollectNow,
    LoginBhvr,
    Quit,
}

pub struct AppState {
    pub paths: AppPaths,
    pub db: StdMutex<Database>,
    pub config: Mutex<UserConfig>,
    pub collector_status: RwLock<CollectorStatus>,
    pub community_status: RwLock<CommunityStatus>,
    pub bhvr: BhvrApiClient,
    pub community: CommunityClient,
    pub wiki: WikiCatalog,
    pub image_cache: ImageCache,
    pub collect_notify: Arc<Notify>,
    pub ui_action_tx: mpsc::UnboundedSender<UiAction>,
    pub events_tx: broadcast::Sender<(String, Value)>,
    pub auth_busy: AtomicBool,
    pub last_silent_auth_at: Mutex<Option<Instant>>,
    pub compact: AtomicBool,
    pub token: String,
}

impl AppState {
    pub fn emit(&self, event: &str, payload: Value) {
        let _ = self.events_tx.send((event.to_string(), payload));
    }

    pub fn find_ui_binary() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let candidate = if cfg!(target_os = "windows") {
                    dir.join("dbd-ui.exe")
                } else {
                    dir.join("dbd-ui")
                };
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        PathBuf::from("dbd-ui")
    }
}
