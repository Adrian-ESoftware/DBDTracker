use dbd_collector::CollectorStatus;
use dbd_community::{CommunityClient, CommunityStatus};
use dbd_core::{AppPaths, Database, ImageCache, UserConfig};
use dbd_wiki::WikiCatalog;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;
use tokio::sync::{RwLock, mpsc};

#[derive(Debug, Clone)]
pub enum CollectorCmd {
    CollectNow { full: bool, manual: bool },
    UpdateInterval(u64),
    SyncCommunity,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterState {
    pub status: String,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_url: String,
    pub progress: u8,
    pub can_auto_install: bool,
    pub message: String,
    pub error: Option<String>,
}

impl Default for UpdaterState {
    fn default() -> Self {
        let ver = env!("CARGO_PKG_VERSION").to_string();
        Self {
            status: "idle".to_string(),
            current_version: ver.clone(),
            latest_version: None,
            release_url: "https://github.com/Adrian-ESoftware/DBDTracker/releases/latest".to_string(),
            progress: 0,
            can_auto_install: false,
            message: format!("Versão atual: v{ver}"),
            error: None,
        }
    }
}

#[derive(Debug)]
pub struct RuntimeFlags {
    pub compact: bool,
    pub click_through: bool,
    pub is_quitting: bool,
    pub always_on_top: bool,
    pub hidden_since: Option<Instant>,
}

impl Default for RuntimeFlags {
    fn default() -> Self {
        Self {
            compact: true,
            click_through: false,
            is_quitting: false,
            always_on_top: true,
            hidden_since: None,
        }
    }
}

pub struct AppState {
    pub paths: AppPaths,
    pub db: Arc<StdMutex<Database>>,
    pub config: Arc<RwLock<UserConfig>>,
    pub collector_status: Arc<RwLock<CollectorStatus>>,
    pub collector_tx: mpsc::Sender<CollectorCmd>,
    pub community_client: Arc<CommunityClient>,
    pub community_status: Arc<RwLock<CommunityStatus>>,
    pub wiki_catalog: Arc<WikiCatalog>,
    pub image_cache: ImageCache,
    pub updater_state: Arc<RwLock<UpdaterState>>,
    pub flags: Arc<StdMutex<RuntimeFlags>>,
}
