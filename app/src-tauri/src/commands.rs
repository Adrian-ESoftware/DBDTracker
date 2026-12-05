use crate::autostart::apply_start_with_system;
use crate::bhvr_login::{clear_bhvr_login, open_bhvr_login_window};
use crate::map_check_bridge::{MapCheckStatus, show_map_preview};
use crate::shortcuts::register_shortcuts;
use crate::state::{AppState, CollectorCmd, UpdaterState};
use crate::tray::hide_main_window;
use crate::updater::{check_for_updates, open_external_url};
use dbd_collector::CollectorStatus;
use dbd_community::{
    BackupSummary, CommunityStatus, LinkEmailResult, cleanup_legacy_session_file,
};
use dbd_core::{
    AssetCatalog, BuildStats, CharacterStat, CompactionReport, DbStats, EntityInspection,
    FilterFacets, GlobalSearchResult, HeatmapResponse, KillDistributionBucket, KillerStat, MapStat,
    MatchNote, MatchPage, MatchQuery, MatchupStats, OfficialSectionRow, OverlaySettingsUpdate,
    OverviewStats, PerkStat, PublicSettings, SessionStats, TopCharacterRow, TrendBucket,
};
use dbd_wiki::{WikiCatalogData, WikiSearchItem};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, Size, State};

fn err_str(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// ── Window & Overlay Commands ──

#[tauri::command]
pub fn hide_overlay(app: AppHandle) {
    hide_main_window(&app);
}

#[tauri::command]
pub fn toggle_size(app: AppHandle, state: State<'_, AppState>) -> bool {
    let compact = {
        let mut f = state.flags.lock().unwrap();
        f.compact = !f.compact;
        f.compact
    };
    if let Some(win) = app.get_webview_window("main") {
        let (w, h) = if compact { (520.0, 680.0) } else { (1200.0, 800.0) };
        let _ = win.set_size(Size::Logical(LogicalSize::new(w, h)));
    }
    compact
}

#[tauri::command]
pub fn toggle_clicks(app: AppHandle, state: State<'_, AppState>) -> bool {
    let val = {
        let mut f = state.flags.lock().unwrap();
        f.click_through = !f.click_through;
        f.click_through
    };
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_ignore_cursor_events(val);
    }
    val
}

#[tauri::command]
pub async fn get_overlay_settings(state: State<'_, AppState>) -> Result<PublicSettings, String> {
    let cfg = state.config.read().await;
    Ok(PublicSettings::from(&*cfg))
}

#[tauri::command]
pub async fn save_overlay_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: OverlaySettingsUpdate,
) -> Result<PublicSettings, String> {
    let (old_always, old_autostart, old_interval, public, shortcut_args) = {
        let mut cfg = state.config.write().await;
        let old_always = cfg.always_on_top;
        let old_autostart = cfg.start_with_system;
        let old_interval = cfg.collector_interval_sec;
        cfg.apply_update(settings.clone());
        cfg.save(&state.paths.config_path()).map_err(err_str)?;
        (
            old_always,
            old_autostart,
            old_interval,
            PublicSettings::from(&*cfg),
            (
                cfg.shortcut_toggle_overlay.clone(),
                cfg.shortcut_toggle_clicks.clone(),
                cfg.shortcut_close_map.clone(),
                cfg.always_on_top,
                cfg.start_with_system,
                cfg.start_minimized,
                cfg.collector_interval_sec,
            ),
        )
    };

    let (t_key, c_key, m_key, always_on_top, start_sys, start_min, interval_sec) = shortcut_args;

    if settings.shortcut_toggle_overlay.is_some()
        || settings.shortcut_toggle_clicks.is_some()
        || settings.shortcut_close_map.is_some()
    {
        register_shortcuts(&app, &t_key, &c_key, &m_key);
    }

    if always_on_top != old_always {
        state.flags.lock().unwrap().always_on_top = always_on_top;
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.set_always_on_top(always_on_top);
        }
    }

    if start_sys != old_autostart || (start_sys && settings.start_minimized.is_some()) {
        let _ = apply_start_with_system(start_sys, start_min);
    }

    if interval_sec != old_interval {
        let _ = state
            .collector_tx
            .send(CollectorCmd::UpdateInterval(interval_sec))
            .await;
    }

    Ok(public)
}

#[tauri::command]
pub async fn show_map_preview_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let cfg = state.config.read().await;
    show_map_preview(
        &app,
        &cfg.overlay_corner,
        cfg.overlay_size,
        cfg.overlay_opacity,
    )
    .map_err(err_str)?;
    Ok(true)
}

#[tauri::command]
pub fn map_check_status() -> MapCheckStatus {
    MapCheckStatus::default()
}

// ── Collector & Auth Commands ──

#[tauri::command]
pub async fn show_login(app: AppHandle) -> Result<(), String> {
    open_bhvr_login_window(&app).await.map_err(err_str)
}

#[tauri::command]
pub async fn finish_login(state: State<'_, AppState>) -> Result<CollectorStatus, String> {
    let _ = state
        .collector_tx
        .send(CollectorCmd::CollectNow {
            full: true,
            manual: true,
        })
        .await;
    Ok(state.collector_status.read().await.clone())
}

#[tauri::command]
pub async fn collect_now(state: State<'_, AppState>) -> Result<CollectorStatus, String> {
    let _ = state
        .collector_tx
        .send(CollectorCmd::CollectNow {
            full: true,
            manual: true,
        })
        .await;
    Ok(state.collector_status.read().await.clone())
}

#[tauri::command]
pub async fn clear_login(app: AppHandle) -> Result<(), String> {
    clear_bhvr_login(&app).await.map_err(err_str)
}

#[tauri::command]
pub async fn collector_status(state: State<'_, AppState>) -> Result<CollectorStatus, String> {
    Ok(state.collector_status.read().await.clone())
}

// ── Core Stats & Analytics Commands ──

#[tauri::command]
pub fn get_overview(state: State<'_, AppState>) -> Result<OverviewStats, String> {
    let db = state.db.lock().unwrap();
    db.get_overview().map_err(err_str)
}

#[tauri::command]
pub fn get_session_stats(
    state: State<'_, AppState>,
    hours: Option<i64>,
) -> Result<SessionStats, String> {
    let db = state.db.lock().unwrap();
    db.get_session_stats(hours.unwrap_or(24)).map_err(err_str)
}

#[tauri::command]
pub fn get_trends(
    state: State<'_, AppState>,
    granularity: Option<String>,
    days: Option<i64>,
) -> Result<Vec<TrendBucket>, String> {
    let db = state.db.lock().unwrap();
    db.get_trends(granularity.as_deref().unwrap_or("day"), days)
        .map_err(err_str)
}

#[tauri::command]
pub fn get_activity_heatmap(
    state: State<'_, AppState>,
    days: Option<i64>,
) -> Result<HeatmapResponse, String> {
    let db = state.db.lock().unwrap();
    db.get_activity_heatmap(days.unwrap_or(180)).map_err(err_str)
}

#[tauri::command]
pub fn get_kill_distribution(
    state: State<'_, AppState>,
) -> Result<Vec<KillDistributionBucket>, String> {
    let db = state.db.lock().unwrap();
    db.get_kill_distribution().map_err(err_str)
}

#[tauri::command]
pub fn get_builds(
    state: State<'_, AppState>,
    role: Option<String>,
    min_matches: Option<usize>,
) -> Result<Vec<BuildStats>, String> {
    let db = state.db.lock().unwrap();
    db.get_builds(role.as_deref().unwrap_or("all"), min_matches.unwrap_or(1))
        .map_err(err_str)
}

#[tauri::command]
pub fn get_matchups(
    state: State<'_, AppState>,
    mode: Option<String>,
    min_matches: Option<usize>,
) -> Result<Vec<MatchupStats>, String> {
    let db = state.db.lock().unwrap();
    db.get_matchups(
        mode.as_deref().unwrap_or("killer_x_map"),
        min_matches.unwrap_or(1),
    )
    .map_err(err_str)
}

#[tauri::command]
pub fn get_killers(state: State<'_, AppState>, global: Option<bool>) -> Result<Vec<KillerStat>, String> {
    let db = state.db.lock().unwrap();
    db.get_killers(global.unwrap_or(false)).map_err(err_str)
}

#[tauri::command]
pub fn get_maps(state: State<'_, AppState>, global: Option<bool>) -> Result<Vec<MapStat>, String> {
    let db = state.db.lock().unwrap();
    db.get_maps(global.unwrap_or(false)).map_err(err_str)
}

#[tauri::command]
pub fn get_perks(
    state: State<'_, AppState>,
    scope: Option<String>,
    global: Option<bool>,
    period: Option<String>,
) -> Result<Vec<PerkStat>, String> {
    let db = state.db.lock().unwrap();
    db.get_perks(
        scope.as_deref().unwrap_or("all"),
        global.unwrap_or(false),
        period.as_deref().unwrap_or("all-time"),
    )
    .map_err(err_str)
}

#[tauri::command]
pub fn get_characters(
    state: State<'_, AppState>,
    role: Option<String>,
    period: Option<String>,
) -> Result<Vec<CharacterStat>, String> {
    let db = state.db.lock().unwrap();
    db.get_characters(
        role.as_deref().unwrap_or("all"),
        period.as_deref().unwrap_or("all-time"),
    )
    .map_err(err_str)
}

#[tauri::command]
pub fn get_official_sections(state: State<'_, AppState>) -> Result<Vec<OfficialSectionRow>, String> {
    let db = state.db.lock().unwrap();
    db.get_official_sections().map_err(err_str)
}

#[tauri::command]
pub fn get_top_characters(state: State<'_, AppState>) -> Result<Vec<TopCharacterRow>, String> {
    let db = state.db.lock().unwrap();
    db.get_top_characters().map_err(err_str)
}

#[tauri::command]
pub fn get_assets(state: State<'_, AppState>) -> Result<AssetCatalog, String> {
    let db = state.db.lock().unwrap();
    db.load_asset_catalog().map_err(err_str)
}

#[tauri::command]
pub fn inspect_entity(
    state: State<'_, AppState>,
    kind: String,
    value: String,
) -> Result<EntityInspection, String> {
    let db = state.db.lock().unwrap();
    db.inspect_entity(&kind, &value).map_err(err_str)
}

// ── Matches Search, FTS5, Facets & Notes ──

#[tauri::command]
pub fn query_matches(state: State<'_, AppState>, query: MatchQuery) -> Result<MatchPage, String> {
    let db = state.db.lock().unwrap();
    db.query_matches(&query).map_err(err_str)
}

#[tauri::command]
pub fn get_filter_facets(state: State<'_, AppState>) -> Result<FilterFacets, String> {
    let db = state.db.lock().unwrap();
    db.get_filter_facets().map_err(err_str)
}

#[tauri::command]
pub fn global_search(
    state: State<'_, AppState>,
    query: String,
) -> Result<GlobalSearchResult, String> {
    let db = state.db.lock().unwrap();
    db.global_search(&query).map_err(err_str)
}

#[tauri::command]
pub fn save_match_note(
    state: State<'_, AppState>,
    match_id: String,
    note: String,
    tags: Vec<String>,
) -> Result<MatchNote, String> {
    let mut db = state.db.lock().unwrap();
    db.upsert_match_note(&match_id, &note, &tags).map_err(err_str)
}

// ── Wiki Catalog Commands ──

#[tauri::command]
pub async fn get_wiki_catalog(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<WikiCatalogData, String> {
    if refresh.unwrap_or(false) {
        Ok(state.wiki_catalog.refresh(true).await)
    } else {
        Ok(state.wiki_catalog.get_data().await)
    }
}

#[tauri::command]
pub async fn search_wiki(
    state: State<'_, AppState>,
    query: String,
    kind: Option<String>,
    role: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<WikiSearchItem>, String> {
    Ok(state
        .wiki_catalog
        .search(&query, kind.as_deref(), role.as_deref(), limit.unwrap_or(100))
        .await)
}

#[tauri::command]
pub async fn translate_wiki_item(
    state: State<'_, AppState>,
    kind: String,
    id: String,
    name: String,
    description: String,
) -> Result<Value, String> {
    if let Ok(Some((name_pt, desc_pt))) = {
        let db = state.db.lock().unwrap();
        db.get_wiki_translation(&kind, &id, "pt-br")
    } {
        return Ok(json!({
            "name": name_pt,
            "description": desc_pt,
            "cached": true
        }));
    }

    let (name_pt, desc_pt) = state
        .wiki_catalog
        .translate_to_pt(&name, &description)
        .await
        .map_err(err_str)?;

    {
        let db = state.db.lock().unwrap();
        let _ = db.save_wiki_translation(&kind, &id, "pt-br", &name_pt, &desc_pt);
    }

    Ok(json!({
        "name": name_pt,
        "description": desc_pt,
        "cached": false
    }))
}

// ── Community Cloud Commands ──

#[tauri::command]
pub async fn community_status(state: State<'_, AppState>) -> Result<CommunityStatus, String> {
    let mut st = state.community_status.read().await.clone();
    let cfg = state.config.read().await;
    st.official_email = cfg.user_email.clone();
    if let Some(sess) = state.community_client.get_session() {
        st.email = sess.email.or_else(|| cfg.community_pending_email.clone());
        st.email_confirmed = sess.email_confirmed;
    }
    Ok(st)
}

#[tauri::command]
pub async fn community_stats(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(state.community_client.fetch_community_stats(false).await)
}

#[tauri::command]
pub async fn set_community_opt_in(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<CommunityStatus, String> {
    if enabled {
        state
            .community_client
            .ensure_session(false)
            .await
            .map_err(err_str)?;
    }
    {
        let mut cfg = state.config.write().await;
        cfg.community_opt_in = enabled;
        cfg.save(&state.paths.config_path()).map_err(err_str)?;
    }
    let next = {
        let mut st = state.community_status.write().await;
        st.enabled = enabled;
        st.message = if enabled {
            "Contribuição anônima ativada.".to_string()
        } else {
            "Contribuição desativada.".to_string()
        };
        st.clone()
    };
    let _ = app.emit("community-status", next.clone());
    if enabled {
        let _ = state.collector_tx.send(CollectorCmd::SyncCommunity).await;
    }
    Ok(next)
}

#[tauri::command]
pub async fn link_community_email(
    app: AppHandle,
    state: State<'_, AppState>,
    email: String,
) -> Result<Value, String> {
    let clean = email.trim().to_string();
    if !clean.contains('@') || !clean.contains('.') {
        return Err("Informe um e-mail válido.".to_string());
    }
    {
        let mut st = state.community_status.write().await;
        st.pending_email = Some(clean.clone());
        st.email = Some(clean.clone());
        st.email_confirmed = false;
        st.message = "Vinculando e-mail para recuperação de conta...".to_string();
        let _ = app.emit("community-status", st.clone());
    }

    let linked: LinkEmailResult = state
        .community_client
        .link_email(&clean)
        .await
        .map_err(err_str)?;

    {
        let mut cfg = state.config.write().await;
        cfg.community_pending_email = None;
        let _ = cfg.save(&state.paths.config_path());
    }

    let next_st = {
        let mut st = state.community_status.write().await;
        st.email = linked.email.clone().or(Some(clean));
        st.email_confirmed = linked.email_confirmed;
        st.pending_email = None;
        st.message = if linked.recovered {
            format!(
                "Conta existente recuperada! ({} partidas na nuvem).",
                linked.total_matches
            )
        } else {
            "E-mail vinculado para recuperação de conta.".to_string()
        };
        st.clone()
    };
    let _ = app.emit("community-status", next_st.clone());

    if linked.recovered && linked.total_matches > 0 {
        let app_c = app.clone();
        tauri::async_runtime::spawn(async move {
            let st_ref = app_c.state::<AppState>();
            if let Ok((matches, _total, token)) = st_ref.community_client.restore_user_matches().await {
                if !matches.is_empty() {
                    let count = matches.len();
                    {
                        let mut db = st_ref.db.lock().unwrap();
                        let _ = db.ingest_matches(&matches);
                        let _ = st_ref.community_client.mark_synced(&mut db, &token, &matches);
                    }
                    let _ = app_c.emit("data-changed", json!({ "source": "cloud-restore" }));
                    let _ = app_c.emit("restore-progress", json!({ "count": count, "phase": "completed" }));
                }
            }
        });
    }

    Ok(json!({
        "status": next_st,
        "recovered": linked.recovered,
        "total_matches": linked.total_matches,
    }))
}

#[tauri::command]
pub async fn restore_community_matches(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    {
        let mut st = state.community_status.write().await;
        st.syncing = true;
        st.message = "Baixando partidas da nuvem...".to_string();
        let _ = app.emit("community-status", st.clone());
    }

    let res = state.community_client.restore_user_matches().await;
    match res {
        Ok((matches, total, token)) => {
            let count = matches.len();
            let (inserted, updated) = if !matches.is_empty() {
                let mut db = state.db.lock().unwrap();
                let ing = db.ingest_matches(&matches).map_err(err_str)?;
                let _ = state.community_client.mark_synced(&mut db, &token, &matches);
                (ing.inserted, ing.updated)
            } else {
                (0, 0)
            };
            {
                let mut st = state.community_status.write().await;
                st.syncing = false;
                st.message = if count > 0 {
                    format!(
                        "Restauração concluída: {inserted} adicionadas, {updated} atualizadas de {total} partidas."
                    )
                } else {
                    "Nenhuma partida encontrada na nuvem para esta conta.".to_string()
                };
                let _ = app.emit("community-status", st.clone());
            }
            if inserted > 0 || updated > 0 {
                let _ = app.emit("data-changed", json!({ "source": "cloud-restore" }));
            }
            let _ = app.emit("restore-progress", json!({ "count": count, "phase": "completed" }));
            Ok(json!({
                "success": true,
                "count": count,
                "total": total,
                "inserted": inserted,
                "updated": updated
            }))
        }
        Err(e) => {
            {
                let mut st = state.community_status.write().await;
                st.syncing = false;
                st.message = format!("Erro ao restaurar partidas: {e}");
                let _ = app.emit("community-status", st.clone());
            }
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub async fn get_cloud_backup_summary(
    state: State<'_, AppState>,
) -> Result<Option<BackupSummary>, String> {
    let summary = state.community_client.get_backup_summary(false).await;
    let local_matches = {
        let db = state.db.lock().unwrap();
        db.count_matches().unwrap_or(0)
    };
    Ok(summary.map(|mut s| {
        s.local_matches = Some(local_matches);
        s
    }))
}

#[tauri::command]
pub async fn recover_community_account(
    app: AppHandle,
    state: State<'_, AppState>,
    email: String,
) -> Result<Value, String> {
    let clean = email.trim().to_string();
    let res = state
        .community_client
        .recover_account(&clean)
        .await
        .map_err(err_str)?;
    let st = {
        let mut st = state.community_status.write().await;
        st.email = res.email.clone();
        st.email_confirmed = true;
        st.message = format!(
            "Conta recuperada com sucesso! {} partidas na nuvem.",
            res.total_matches
        );
        st.clone()
    };
    let _ = app.emit("community-status", st.clone());
    Ok(json!({ "total_matches": res.total_matches, "communityStatus": st }))
}

// ── Maintenance, Backup, Export & Image Cache ──

#[tauri::command]
pub fn get_db_stats(state: State<'_, AppState>) -> Result<DbStats, String> {
    let db = state.db.lock().unwrap();
    db.get_db_stats(&state.paths).map_err(err_str)
}

#[tauri::command]
pub fn create_manual_backup(state: State<'_, AppState>) -> Result<String, String> {
    let db = state.db.lock().unwrap();
    let path = db.create_manual_backup(&state.paths).map_err(err_str)?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn compact_database(state: State<'_, AppState>) -> Result<CompactionReport, String> {
    let mut db = state.db.lock().unwrap();
    db.compact_database().map_err(err_str)
}

#[tauri::command]
pub fn cleanup_community_session(state: State<'_, AppState>) -> Result<Value, String> {
    let mut db = state.db.lock().unwrap();
    let (before, after, imported) =
        cleanup_legacy_session_file(&state.paths.community_session_path(), &mut db)
            .map_err(err_str)?;
    Ok(json!({
        "before_bytes": before,
        "after_bytes": after,
        "imported_keys": imported
    }))
}

#[tauri::command]
pub fn export_matches(
    state: State<'_, AppState>,
    query: MatchQuery,
    format: String,
) -> Result<Value, String> {
    let db = state.db.lock().unwrap();
    let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let export_dir = state.paths.data_dir().join("exports");
    let (path, count) = if format.eq_ignore_ascii_case("json") {
        let p = export_dir.join(format!("dbd-matches-{ts}.json"));
        let c = db.export_matches_json(&query, &p).map_err(err_str)?;
        (p, c)
    } else {
        let p = export_dir.join(format!("dbd-matches-{ts}.csv"));
        let c = db.export_matches_csv(&query, &p).map_err(err_str)?;
        (p, c)
    };
    Ok(json!({
        "path": path.display().to_string(),
        "count": count
    }))
}

#[tauri::command]
pub async fn cache_image(state: State<'_, AppState>, url: String) -> Result<String, String> {
    let path = state.image_cache.get_or_fetch(&url).await.map_err(err_str)?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn clear_image_cache(state: State<'_, AppState>) -> Result<usize, String> {
    state.image_cache.clear().map_err(err_str)
}

// ── Updater Commands ──

#[tauri::command]
pub async fn updater_status(state: State<'_, AppState>) -> Result<UpdaterState, String> {
    Ok(state.updater_state.read().await.clone())
}

#[tauri::command]
pub async fn check_updates_cmd(app: AppHandle) -> Result<UpdaterState, String> {
    Ok(check_for_updates(&app).await)
}

#[tauri::command]
pub async fn open_release_page(state: State<'_, AppState>) -> Result<(), String> {
    let url = state.updater_state.read().await.release_url.clone();
    open_external_url(&url);
    Ok(())
}
