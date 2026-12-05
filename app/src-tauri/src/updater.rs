use crate::state::{AppState, UpdaterState};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

const GITHUB_REPO: &str = "Adrian-ESoftware/DBDTracker";

fn parse_semver(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches(['v', 'V']).split('-').next().unwrap_or("0");
    let mut parts = clean.split('.').map(|s| s.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub async fn check_for_updates(app: &AppHandle) -> UpdaterState {
    let state_ref = app.state::<AppState>();
    let current = env!("CARGO_PKG_VERSION").to_string();

    {
        let mut st = state_ref.updater_state.write().await;
        st.status = "checking".to_string();
        st.error = None;
        st.message = "Verificando atualizações no GitHub...".to_string();
        let _ = app.emit("updater-status", st.clone());
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .unwrap_or_default();

    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let res = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", format!("DBD-Tracker-Overlay/{current}"))
        .send()
        .await;

    let next_state = match res {
        Ok(resp) if resp.status().is_success() => {
            let release: Value = resp.json().await.unwrap_or(Value::Null);
            let tag = release
                .get("tag_name")
                .or_else(|| release.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim_start_matches(['v', 'V'])
                .to_string();
            let html_url = release
                .get("html_url")
                .and_then(|v| v.as_str())
                .unwrap_or("https://github.com/Adrian-ESoftware/DBDTracker/releases/latest")
                .to_string();

            if !tag.is_empty() && parse_semver(&tag) > parse_semver(&current) {
                UpdaterState {
                    status: "available".to_string(),
                    current_version: current,
                    latest_version: Some(tag.clone()),
                    release_url: html_url,
                    progress: 0,
                    can_auto_install: false,
                    message: format!("Nova versão v{tag} disponível no GitHub."),
                    error: None,
                }
            } else {
                UpdaterState {
                    status: "up-to-date".to_string(),
                    current_version: current.clone(),
                    latest_version: Some(if tag.is_empty() { current.clone() } else { tag }),
                    release_url: html_url,
                    progress: 0,
                    can_auto_install: false,
                    message: format!("Você está na versão mais recente (v{current})."),
                    error: None,
                }
            }
        }
        Ok(resp) => UpdaterState {
            status: "error".to_string(),
            current_version: current,
            latest_version: None,
            release_url: format!("https://github.com/{GITHUB_REPO}/releases/latest"),
            progress: 0,
            can_auto_install: false,
            message: format!("GitHub Releases retornou HTTP {}", resp.status()),
            error: Some(format!("HTTP {}", resp.status())),
        },
        Err(err) => UpdaterState {
            status: "error".to_string(),
            current_version: current,
            latest_version: None,
            release_url: format!("https://github.com/{GITHUB_REPO}/releases/latest"),
            progress: 0,
            can_auto_install: false,
            message: format!("Erro ao verificar atualização: {err}"),
            error: Some(err.to_string()),
        },
    };

    *state_ref.updater_state.write().await = next_state.clone();
    let _ = app.emit("updater-status", next_state.clone());
    next_state
}

pub fn open_external_url(url: &str) {
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
}
