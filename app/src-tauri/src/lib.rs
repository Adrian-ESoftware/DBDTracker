mod autostart;
mod bhvr_login;
mod commands;
mod map_check_bridge;
mod shortcuts;
mod state;
mod tray;
mod updater;

use chrono::Utc;
use dbd_collector::{BhvrApiClient, CollectorStatus, extract_auth_token};
use dbd_community::{
    CommunityClient, CommunityStatus, DEFAULT_COMMUNITY_API_URL,
    import_legacy_synced_keys_to_db,
};
use dbd_core::{AppPaths, Database, ImageCache, UserConfig};
use dbd_wiki::WikiCatalog;
use serde_json::json;
use state::{AppState, CollectorCmd, RuntimeFlags, UpdaterState};
use std::sync::{Arc, Mutex as StdMutex};
use tauri::Manager;
use tokio::sync::{RwLock, mpsc};
use tray::{attach_main_window_handlers, setup_tray, spawn_hibernation_watcher};

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,dbd_core=info,dbd_collector=info".into()),
        )
        .init();

    let paths = AppPaths::resolve().expect("Falha ao resolver diretório de dados");
    let config = UserConfig::load(&paths.config_path());
    let mut db = Database::open(&paths.db_path(), config.user_email.clone())
        .expect("Falha ao abrir banco SQLite local");

    // Import any legacy community synced keys into SQLite without altering existing files yet
    if let Err(e) = import_legacy_synced_keys_to_db(&paths.community_session_path(), &mut db) {
        tracing::warn!("Aviso ao importar chaves sincronizadas da comunidade: {e}");
    }

    let initial_logged_in = config
        .auth_store
        .as_ref()
        .and_then(extract_auth_token)
        .is_some();

    let initial_collector_status = CollectorStatus {
        message: if initial_logged_in {
            "Sessão oficial ativa.".to_string()
        } else {
            "Sessão desconectada. Faça login uma vez.".to_string()
        },
        logged_in: initial_logged_in,
        collecting: false,
        last_run: None,
        user_email: config.user_email.clone(),
    };

    let community_client = Arc::new(CommunityClient::new(
        Some(DEFAULT_COMMUNITY_API_URL),
        paths.community_session_path(),
    ));
    let sess = community_client.get_session();
    let initial_comm_status = CommunityStatus {
        configured: true,
        enabled: config.community_opt_in,
        syncing: false,
        email: sess
            .as_ref()
            .and_then(|s| s.email.clone())
            .or_else(|| config.community_pending_email.clone()),
        pending_email: config.community_pending_email.clone(),
        official_email: config.user_email.clone(),
        email_confirmed: sess.map(|s| s.email_confirmed).unwrap_or(false),
        message: if config.community_opt_in {
            "Contribuição anônima ativada.".to_string()
        } else {
            "Contribuição desativada.".to_string()
        },
    };

    let wiki_catalog = Arc::new(WikiCatalog::new(paths.wiki_cache_path()));
    let image_cache = ImageCache::new(paths.image_cache_dir());

    let (collector_tx, collector_rx) = mpsc::channel::<CollectorCmd>(32);

    let initial_flags = RuntimeFlags {
        compact: true,
        click_through: false,
        is_quitting: false,
        always_on_top: config.always_on_top,
        hidden_since: None,
    };

    let app_state = AppState {
        paths,
        db: Arc::new(StdMutex::new(db)),
        config: Arc::new(RwLock::new(config.clone())),
        collector_status: Arc::new(RwLock::new(initial_collector_status)),
        collector_tx: collector_tx.clone(),
        community_client,
        community_status: Arc::new(RwLock::new(initial_comm_status)),
        wiki_catalog,
        image_cache,
        updater_state: Arc::new(RwLock::new(UpdaterState::default())),
        flags: Arc::new(StdMutex::new(initial_flags)),
    };

    let start_minimized = config.start_minimized || std::env::args().any(|a| a == "--minimized");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_or_recreate_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::hide_overlay,
            commands::toggle_size,
            commands::toggle_clicks,
            commands::get_overlay_settings,
            commands::save_overlay_settings,
            commands::show_map_preview_cmd,
            commands::map_check_status,
            commands::show_login,
            commands::finish_login,
            commands::collect_now,
            commands::clear_login,
            commands::collector_status,
            commands::get_overview,
            commands::get_session_stats,
            commands::get_trends,
            commands::get_activity_heatmap,
            commands::get_kill_distribution,
            commands::get_builds,
            commands::get_matchups,
            commands::get_killers,
            commands::get_maps,
            commands::get_perks,
            commands::get_characters,
            commands::get_official_sections,
            commands::get_top_characters,
            commands::get_assets,
            commands::inspect_entity,
            commands::query_matches,
            commands::get_filter_facets,
            commands::global_search,
            commands::save_match_note,
            commands::get_wiki_catalog,
            commands::search_wiki,
            commands::translate_wiki_item,
            commands::community_status,
            commands::community_stats,
            commands::set_community_opt_in,
            commands::link_community_email,
            commands::restore_community_matches,
            commands::get_cloud_backup_summary,
            commands::recover_community_account,
            commands::get_db_stats,
            commands::create_manual_backup,
            commands::compact_database,
            commands::cleanup_community_session,
            commands::export_matches,
            commands::cache_image,
            commands::clear_image_cache,
            commands::updater_status,
            commands::check_updates_cmd,
            commands::open_release_page,
        ])
        .setup(move |app| {
            use tauri::Manager;
            let handle = app.handle().clone();

            if let Some(win) = handle.get_webview_window("main") {
                attach_main_window_handlers(&handle, &win);
                let _ = win.set_always_on_top(config.always_on_top);
                if !start_minimized {
                    let _ = win.show();
                } else {
                    let state_ref = handle.state::<AppState>();
                    let mut f = state_ref.flags.lock().unwrap();
                    f.hidden_since = Some(std::time::Instant::now());
                }
            }

            if let Err(e) = setup_tray(&handle) {
                tracing::warn!("Falha ao configurar bandeja do sistema: {e}");
            }

            shortcuts::register_shortcuts(
                &handle,
                &config.shortcut_toggle_overlay,
                &config.shortcut_toggle_clicks,
                &config.shortcut_close_map,
            );

            if config.start_with_system {
                let _ = autostart::apply_start_with_system(true, config.start_minimized);
            }

            spawn_hibernation_watcher(handle.clone());
            spawn_background_workers(handle, collector_rx, collector_tx);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Erro ao construir aplicação Tauri")
        .run(|app_handle, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                let quitting = app_handle
                    .state::<AppState>()
                    .flags
                    .lock()
                    .unwrap()
                    .is_quitting;
                if !quitting {
                    api.prevent_exit();
                }
            }
        });
}

fn spawn_background_workers(
    app: tauri::AppHandle,
    mut rx: mpsc::Receiver<CollectorCmd>,
    tx: mpsc::Sender<CollectorCmd>,
) {
    use tauri::{Emitter, Manager};

    // Wiki refresh + initial update check
    let app_wiki = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
        let state = app_wiki.state::<AppState>();
        let _ = state.wiki_catalog.refresh(false).await;
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        let _ = updater::check_for_updates(&app_wiki).await;
    });

    // Event-driven collector loop
    tauri::async_runtime::spawn(async move {
        let client = BhvrApiClient::new();
        let mut interval_sec = {
            let state = app.state::<AppState>();
            let sec = state.config.read().await.collector_interval_sec.clamp(5, 300);
            sec
        };
        let mut last_full_sync_at: Option<std::time::Instant> = None;
        let mut last_silent_refresh_at: Option<std::time::Instant> = None;

        // Trigger initial collection shortly after startup
        let tx_boot = tx.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let _ = tx_boot
                .send(CollectorCmd::CollectNow {
                    full: true,
                    manual: false,
                })
                .await;
            let _ = tx_boot.send(CollectorCmd::SyncCommunity).await;
        });

        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval_sec));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // Consume immediate first tick
        ticker.tick().await;

        loop {
            let cmd = tokio::select! {
                _ = ticker.tick() => Some(CollectorCmd::CollectNow { full: false, manual: false }),
                maybe_cmd = rx.recv() => maybe_cmd,
            };

            let Some(cmd) = cmd else {
                break;
            };

            match cmd {
                CollectorCmd::UpdateInterval(new_sec) => {
                    interval_sec = new_sec.clamp(5, 300);
                    ticker = tokio::time::interval(std::time::Duration::from_secs(interval_sec));
                    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    ticker.tick().await;
                }
                CollectorCmd::SyncCommunity => {
                    sync_community_background(&app).await;
                }
                CollectorCmd::CollectNow { full, manual } => {
                    let state = app.state::<AppState>();
                    let (auth_store_opt, provider, known_email) = {
                        let cfg = state.config.read().await;
                        (
                            cfg.auth_store.clone(),
                            cfg.provider.clone().unwrap_or_else(|| "steam".to_string()),
                            cfg.user_email.clone(),
                        )
                    };

                    let can_try_silent = manual
                        || last_silent_refresh_at
                            .map(|t| t.elapsed() > std::time::Duration::from_secs(300))
                            .unwrap_or(true);

                    let active_auth_store = match auth_store_opt {
                        Some(store) if extract_auth_token(&store).is_some() => Some(store),
                        _ if can_try_silent => {
                            last_silent_refresh_at = Some(std::time::Instant::now());
                            bhvr_login::try_silent_auth_from_session(&app).await
                        }
                        _ => None,
                    };

                    let Some(mut auth_store) = active_auth_store else {
                        let mut st = state.collector_status.write().await;
                        st.logged_in = false;
                        st.collecting = false;
                        st.message = "Sessão desconectada. Abra o login uma vez.".to_string();
                        let _ = app.emit("collector-status", st.clone());
                        continue;
                    };

                    let needs_full = full
                        || last_full_sync_at
                            .map(|t| t.elapsed() > std::time::Duration::from_secs(180))
                            .unwrap_or(true);

                    {
                        let mut st = state.collector_status.write().await;
                        st.collecting = true;
                        if manual {
                            st.message = "Atualizando dados via API em segundo plano...".to_string();
                        }
                        let _ = app.emit("collector-status", st.clone());
                    }

                    let mut outcome = client
                        .collect_once(&auth_store, &provider, needs_full, known_email.as_deref())
                        .await;

                    if outcome.unauthorized {
                        last_silent_refresh_at = Some(std::time::Instant::now());
                        if let Some(refreshed) = bhvr_login::try_silent_auth_from_session(&app).await {
                            auth_store = refreshed;
                            outcome = client
                                .collect_once(&auth_store, &provider, needs_full, known_email.as_deref())
                                .await;
                        }
                    }

                    if outcome.unauthorized {
                        {
                            let mut cfg = state.config.write().await;
                            cfg.auth_store = None;
                            let _ = cfg.save(&state.paths.config_path());
                        }
                        let mut st = state.collector_status.write().await;
                        st.logged_in = false;
                        st.collecting = false;
                        st.message = outcome
                            .error_message
                            .unwrap_or_else(|| "Sessão expirada. Abra o login uma vez.".to_string());
                        let _ = app.emit("collector-status", st.clone());
                        continue;
                    }

                    if needs_full {
                        last_full_sync_at = Some(std::time::Instant::now());
                    }

                    if let Some(new_email) = &outcome.user_email {
                        let mut cfg = state.config.write().await;
                        if cfg.user_email.as_deref() != Some(new_email.as_str()) {
                            cfg.user_email = Some(new_email.clone());
                            let _ = cfg.save(&state.paths.config_path());
                            let mut db = state.db.lock().unwrap();
                            db.set_user_email(Some(new_email.clone()));
                        }
                    }

                    let mut data_changed = false;
                    {
                        let mut db = state.db.lock().unwrap();
                        if !outcome.matches.is_empty() {
                            if let Ok(ing) = db.ingest_matches(&outcome.matches) {
                                if ing.inserted > 0 || ing.updated > 0 {
                                    data_changed = true;
                                }
                            }
                        }
                        for sec in &outcome.official_sections {
                            if db.ingest_official_sections(sec).is_ok() {
                                data_changed = true;
                            }
                        }
                        if !outcome.snapshots.is_empty() {
                            let _ = db.ingest_snapshots(&outcome.snapshots);
                        }
                    }

                    let now_iso = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                    {
                        let mut st = state.collector_status.write().await;
                        st.collecting = false;
                        st.logged_in = true;
                        st.last_run = Some(now_iso);
                        st.user_email = state.config.read().await.user_email.clone();
                        st.message = if data_changed {
                            "Nova partida detectada! Estatísticas atualizadas.".to_string()
                        } else {
                            "Dados atualizados via API.".to_string()
                        };
                        let _ = app.emit("collector-status", st.clone());
                    }

                    if data_changed {
                        let _ = app.emit("data-changed", json!({ "source": "collector" }));
                        sync_community_background(&app).await;
                    }
                }
            }
        }
    });
}

async fn sync_community_background(app: &tauri::AppHandle) {
    use tauri::{Emitter, Manager};
    let state = app.state::<AppState>();
    let opt_in = state.config.read().await.community_opt_in;
    if !opt_in {
        return;
    }

    let (all_matches, token_opt) = {
        let db = state.db.lock().unwrap();
        let all = db.get_all_saved_matches_for_sync().unwrap_or_default();
        let tok = state.community_client.get_session().map(|s| s.token);
        (all, tok)
    };
    if all_matches.is_empty() {
        return;
    }

    let pending = if let Some(tok) = token_opt {
        let db = state.db.lock().unwrap();
        state
            .community_client
            .pending_matches_for_token(&db, &tok, &all_matches)
    } else {
        all_matches.clone()
    };

    if pending.is_empty() {
        return;
    }

    {
        let mut st = state.community_status.write().await;
        st.syncing = true;
        st.message = format!("Sincronizando {} partida(s)...", pending.len());
        let _ = app.emit("community-status", st.clone());
    }

    match state.community_client.ensure_session(false).await {
        Ok(session) => {
            match state
                .community_client
                .upload_pending_batches(&session.token, pending, all_matches.len())
                .await
            {
                Ok((summary, synced)) => {
                    if !synced.is_empty() {
                        let mut db = state.db.lock().unwrap();
                        let _ = state
                            .community_client
                            .mark_synced(&mut db, &session.token, &synced);
                    }
                    let mut st = state.community_status.write().await;
                    st.syncing = false;
                    st.message = format!(
                        "{} partida(s) sincronizada(s) na comunidade.",
                        summary.total
                    );
                    let _ = app.emit("community-status", st.clone());
                }
                Err(e) => {
                    let mut st = state.community_status.write().await;
                    st.syncing = false;
                    st.message = e.to_string();
                    let _ = app.emit("community-status", st.clone());
                }
            }
        }
        Err(e) => {
            let mut st = state.community_status.write().await;
            st.syncing = false;
            st.message = format!("Falha na sessão comunitária: {e}");
            let _ = app.emit("community-status", st.clone());
        }
    }
}
