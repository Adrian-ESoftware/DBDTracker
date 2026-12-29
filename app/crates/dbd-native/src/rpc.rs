use crate::collector::{
    restore_and_update_community_status, run_auth_helper, run_collect_cycle,
    sync_community_pending,
};
use crate::state::{AppState, UiAction};
use dbd_community::cleanup_legacy_session_file;
use dbd_core::models::MatchQuery;
use dbd_core::{OverlaySettingsUpdate, PublicSettings};
#[cfg(target_os = "windows")]
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct RpcPayload {
    pub cmd: String,
    #[serde(default)]
    pub args: Value,
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(|v| v.as_str())
}

fn arg_bool(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

fn arg_i64(args: &Value, key: &str, default: i64) -> i64 {
    args.get(key).and_then(|v| v.as_i64()).unwrap_or(default)
}

pub async fn dispatch(state: Arc<AppState>, req: RpcPayload) -> anyhow::Result<Value> {
    let args = &req.args;
    match req.cmd.as_str() {
        // Window / Overlay
        "hide_overlay" => {
            let _ = state.ui_action_tx.send(UiAction::HideUi);
            Ok(Value::Null)
        }
        "toggle_size" => {
            let next = !state.compact.load(Ordering::Acquire);
            state.compact.store(next, Ordering::Release);
            let _ = state.ui_action_tx.send(UiAction::ToggleCompact);
            Ok(json!(next))
        }
        "toggle_clicks" => Ok(json!(false)),
        "get_overlay_settings" => {
            let cfg = state.config.lock().await;
            Ok(serde_json::to_value(PublicSettings::from(&*cfg))?)
        }
        "save_overlay_settings" => {
            let patch: OverlaySettingsUpdate = serde_json::from_value(
                args.get("settings").cloned().unwrap_or_else(|| json!({})),
            )?;
            let pub_settings = {
                let mut cfg = state.config.lock().await;
                cfg.apply_update(patch);
                cfg.save(&state.paths.config_path())?;
                PublicSettings::from(&*cfg)
            };
            state.collect_notify.notify_one();
            Ok(serde_json::to_value(pub_settings)?)
        }
        "show_map_preview_cmd" => Ok(json!(false)),
        "map_check_status" => Ok(json!({ "running": false, "available": false })),

        // BHVR Auth & Collector
        "collector_status" => Ok(serde_json::to_value(&*state.collector_status.read().await)?),
        "show_login" => {
            if !state.auth_busy.swap(true, Ordering::AcqRel) {
                let st = state.clone();
                tokio::spawn(async move {
                    {
                        let mut cs = st.collector_status.write().await;
                        cs.message = "Aguardando login oficial BHVR...".to_string();
                        st.emit("collector-status", serde_json::to_value(&*cs).unwrap_or(Value::Null));
                    }
                    let res = run_auth_helper(false).await;
                    st.auth_busy.store(false, Ordering::Release);
                    match res {
                        Ok(val) => {
                            *st.last_silent_auth_at.lock().await = None;
                            {
                                let mut cfg = st.config.lock().await;
                                cfg.auth_store = Some(val);
                                let _ = cfg.save(&st.paths.config_path());
                            }
                            run_collect_cycle(&st, false).await;
                        }
                        Err(e) => {
                            let mut cs = st.collector_status.write().await;
                            cs.message = format!("Login cancelado: {e}");
                            st.emit("collector-status", serde_json::to_value(&*cs).unwrap_or(Value::Null));
                        }
                    }
                });
            } else {
                let mut cs = state.collector_status.write().await;
                cs.message = "Login BHVR já está em andamento...".to_string();
                state.emit("collector-status", serde_json::to_value(&*cs).unwrap_or(Value::Null));
            }
            Ok(Value::Null)
        }
        "finish_login" | "collect_now" => {
            let snap = run_collect_cycle(&state, true).await;
            Ok(serde_json::to_value(snap)?)
        }
        "clear_login" => {
            *state.last_silent_auth_at.lock().await = None;
            {
                let mut cfg = state.config.lock().await;
                cfg.auth_store = None;
                let _ = cfg.save(&state.paths.config_path());
            }
            let mut cs = state.collector_status.write().await;
            cs.logged_in = false;
            cs.message = "Desconectado da conta BHVR.".to_string();
            state.emit("collector-status", serde_json::to_value(&*cs).unwrap_or(Value::Null));
            Ok(Value::Null)
        }

        // Analytics & Stats
        "get_overview" => {
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_overview()?)?)
        }
        "get_session_stats" => {
            let hours = arg_i64(args, "hours", 24);
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_session_stats(hours)?)?)
        }
        "get_trends" => {
            let gran = arg_str(args, "granularity").unwrap_or("day");
            let days = args.get("days").and_then(|v| v.as_i64());
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_trends(gran, days)?)?)
        }
        "get_activity_heatmap" => {
            let days = arg_i64(args, "days", 180);
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_activity_heatmap(days)?)?)
        }
        "get_kill_distribution" => {
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_kill_distribution()?)?)
        }
        "get_builds" => {
            let role = arg_str(args, "role").unwrap_or("all");
            let min_matches = arg_i64(args, "minMatches", 1).max(1) as usize;
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_builds(role, min_matches)?)?)
        }
        "get_matchups" => {
            let mode = arg_str(args, "mode").unwrap_or("killer_x_map");
            let min_matches = arg_i64(args, "minMatches", 1).max(1) as usize;
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_matchups(mode, min_matches)?)?)
        }
        "get_killers" => {
            let global = arg_bool(args, "global", false);
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_killers(global)?)?)
        }
        "get_maps" => {
            let global = arg_bool(args, "global", false);
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_maps(global)?)?)
        }
        "get_perks" => {
            let scope = arg_str(args, "scope").unwrap_or("all");
            let global = arg_bool(args, "global", false);
            let period = arg_str(args, "period").unwrap_or("all-time");
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_perks(scope, global, period)?)?)
        }
        "get_characters" => {
            let role = arg_str(args, "role").unwrap_or("all");
            let period = arg_str(args, "period").unwrap_or("all-time");
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_characters(role, period)?)?)
        }
        "get_official_sections" => {
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_official_sections()?)?)
        }
        "get_top_characters" => {
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_top_characters()?)?)
        }
        "get_assets" => {
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.load_asset_catalog()?)?)
        }
        "inspect_entity" => {
            let kind = arg_str(args, "kind").unwrap_or("killer");
            let value = arg_str(args, "value").unwrap_or("");
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.inspect_entity(kind, value)?)?)
        }

        // Matches & Notes & Search
        "query_matches" => {
            let query: MatchQuery = serde_json::from_value(
                args.get("query").cloned().unwrap_or_else(|| json!({})),
            )?;
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.query_matches(&query)?)?)
        }
        "get_filter_facets" => {
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_filter_facets()?)?)
        }
        "global_search" => {
            let query = arg_str(args, "query").unwrap_or("").trim();
            let expanded = state.wiki.expand_search_terms(query).await;
            let db = state.db.lock().unwrap();
            let mut res = db.global_search(query)?;
            if !expanded.is_empty() {
                for term in expanded.into_iter().take(6) {
                    if let Ok(extra) = db.global_search(&term) {
                        for v in extra.maps {
                            if !res.maps.contains(&v) && res.maps.len() < 5 {
                                res.maps.push(v);
                            }
                        }
                        for v in extra.killers {
                            if !res.killers.contains(&v) && res.killers.len() < 5 {
                                res.killers.push(v);
                            }
                        }
                        for v in extra.characters {
                            if !res.characters.contains(&v) && res.characters.len() < 5 {
                                res.characters.push(v);
                            }
                        }
                        for v in extra.perks {
                            if !res.perks.contains(&v) && res.perks.len() < 6 {
                                res.perks.push(v);
                            }
                        }
                        for m in extra.matches {
                            if !res.matches.iter().any(|x| x.id == m.id) && res.matches.len() < 5 {
                                res.matches.push(m);
                            }
                        }
                    }
                }
            }
            Ok(serde_json::to_value(res)?)
        }
        "save_match_note" => {
            let match_id = arg_str(args, "matchId").unwrap_or("");
            let note = arg_str(args, "note").unwrap_or("");
            let tags: Vec<String> = args
                .get("tags")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let mut db = state.db.lock().unwrap();
            let saved = db.upsert_match_note(match_id, note, &tags)?;
            Ok(serde_json::to_value(saved)?)
        }

        // Wiki
        "get_wiki_catalog" => {
            let refresh = arg_bool(args, "refresh", false);
            let data = if refresh {
                state.wiki.refresh(true).await
            } else {
                state.wiki.get_data().await
            };
            Ok(serde_json::to_value(data)?)
        }
        "search_wiki" => {
            let query = arg_str(args, "query").unwrap_or("");
            let kind = arg_str(args, "kind");
            let role = arg_str(args, "role");
            let limit = arg_i64(args, "limit", 100).max(1) as usize;
            let items = state.wiki.search(query, kind, role, limit).await;
            Ok(serde_json::to_value(items)?)
        }
        "translate_wiki_item" => {
            let kind = arg_str(args, "kind").unwrap_or("perk");
            let id = arg_str(args, "id").unwrap_or("");
            let name = arg_str(args, "name").unwrap_or("");
            let desc = arg_str(args, "description").unwrap_or("");
            let (official_name, official_desc) = state.wiki.official_pt_entry(kind, id, name);
            if let (Some(n), Some(d)) = (&official_name, &official_desc) {
                return Ok(json!({ "name": n, "description": d, "cached": true, "official": true }));
            }
            if let Ok(Some((cached_n, cached_d))) = state.db.lock().unwrap().get_wiki_translation(kind, id, "pt-br") {
                let stale_en = !desc.trim().is_empty() && cached_d.trim() == desc.trim();
                if !stale_en && !cached_d.trim().is_empty() {
                    let final_n = official_name.clone().unwrap_or(cached_n);
                    let final_d = official_desc.clone().unwrap_or(cached_d);
                    if official_name.is_some() || official_desc.is_some() {
                        let _ = state.db.lock().unwrap().save_wiki_translation(kind, id, "pt-br", &final_n, &final_d);
                    }
                    return Ok(json!({
                        "name": final_n,
                        "description": final_d,
                        "cached": true,
                        "official": official_name.is_some()
                    }));
                }
            }
            let (final_n, final_d) = if let Some(off_n) = official_name.clone() {
                let d = match official_desc {
                    Some(off_d) => off_d,
                    None => state.wiki.translate_description_to_pt(desc).await?,
                };
                (off_n, d)
            } else {
                let (auto_n, auto_d) = state.wiki.translate_to_pt(name, desc).await?;
                (auto_n, official_desc.unwrap_or(auto_d))
            };
            if !final_d.trim().is_empty() && final_d.trim() != desc.trim() {
                let _ = state
                    .db
                    .lock()
                    .unwrap()
                    .save_wiki_translation(kind, id, "pt-br", &final_n, &final_d);
            }
            Ok(json!({
                "name": final_n,
                "description": final_d,
                "cached": false,
                "official": official_name.is_some()
            }))
        }

        // Community D1
        "community_status" => Ok(serde_json::to_value(&*state.community_status.read().await)?),
        "community_stats" => Ok(state.community.fetch_community_stats(false).await),
        "set_community_opt_in" => {
            let enabled = arg_bool(args, "enabled", false);
            {
                let mut cfg = state.config.lock().await;
                cfg.community_opt_in = enabled;
                let _ = cfg.save(&state.paths.config_path());
            }
            {
                let mut cs = state.community_status.write().await;
                cs.enabled = enabled;
                cs.message = if enabled {
                    "Contribuição ativada.".to_string()
                } else {
                    "Contribuição desativada.".to_string()
                };
                state.emit("community-status", serde_json::to_value(&*cs).unwrap_or(Value::Null));
            }
            if enabled {
                let st = state.clone();
                tokio::spawn(async move {
                    let _ = sync_community_pending(&st).await;
                });
            }
            Ok(serde_json::to_value(&*state.community_status.read().await)?)
        }
        "link_community_email" => {
            let email = arg_str(args, "email").unwrap_or("");
            let res = state.community.link_email(email).await?;
            restore_and_update_community_status(
                &state,
                res.email.clone(),
                res.email_confirmed,
                None,
                res.total_matches,
                res.recovered,
                "E-mail vinculado",
            )
            .await;
            Ok(serde_json::to_value(res)?)
        }
        "recover_community_account" => {
            let email = arg_str(args, "email").unwrap_or("");
            let res = state.community.recover_account(email).await?;
            restore_and_update_community_status(
                &state,
                res.email.clone(),
                res.email_confirmed,
                None,
                res.total_matches,
                true,
                "Conta recuperada",
            )
            .await;
            Ok(serde_json::to_value(res)?)
        }
        "restore_community_matches" => {
            let (matches, count, msg) = state.community.restore_user_matches().await?;
            let inserted = state
                .db
                .lock()
                .unwrap()
                .ingest_matches(&matches)
                .map(|r| r.inserted)
                .unwrap_or(0);
            state.emit("data-changed", json!({ "inserted": inserted }));
            Ok(json!({ "restored": count, "inserted": inserted, "message": msg }))
        }
        "get_cloud_backup_summary" => {
            let mut sum = state.community.get_backup_summary(true).await;
            if let Some(ref mut s) = sum {
                s.local_matches = Some(state.db.lock().unwrap().count_matches().unwrap_or(0));
            }
            Ok(serde_json::to_value(sum)?)
        }

        // Maintenance & Export
        "get_db_stats" => {
            let db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.get_db_stats(&state.paths)?)?)
        }
        "create_manual_backup" => {
            let db = state.db.lock().unwrap();
            let path = db.create_manual_backup(&state.paths)?;
            Ok(json!(path.display().to_string()))
        }
        "compact_database" => {
            let mut db = state.db.lock().unwrap();
            Ok(serde_json::to_value(db.compact_database()?)?)
        }
        "cleanup_community_session" => {
            let mut db = state.db.lock().unwrap();
            let (before, after, imported) =
                cleanup_legacy_session_file(&state.paths.community_session_path(), &mut db)?;
            Ok(json!({ "beforeBytes": before, "afterBytes": after, "importedKeys": imported }))
        }
        "export_matches" => {
            let query: MatchQuery = serde_json::from_value(
                args.get("query").cloned().unwrap_or_else(|| json!({})),
            )?;
            let format = arg_str(args, "format").unwrap_or("csv");
            let ext = if format == "json" { "json" } else { "csv" };
            let out_path = rfd::AsyncFileDialog::new()
                .set_file_name(format!("dbd_matches.{ext}"))
                .save_file()
                .await
                .map(|f| f.path().to_path_buf())
                .ok_or_else(|| anyhow::anyhow!("Exportação cancelada"))?;
            let db = state.db.lock().unwrap();
            let count = if ext == "json" {
                db.export_matches_json(&query, &out_path)?
            } else {
                db.export_matches_csv(&query, &out_path)?
            };
            Ok(json!({ "path": out_path.display().to_string(), "count": count }))
        }
        "clear_image_cache" => {
            let cleared = state.image_cache.clear()?;
            Ok(json!(cleared))
        }

        // Updater (GitHub Releases)
        "updater_status" | "check_updates_cmd" => {
            let current = env!("CARGO_PKG_VERSION");
            let release_url = "https://github.com/Adrian-ESoftware/DBDTracker/releases/latest";
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .unwrap_or_default();

            let checking = json!({
                "status": "checking",
                "currentVersion": current,
                "latestVersion": Value::Null,
                "releaseUrl": release_url,
                "progress": 0,
                "canAutoInstall": false,
                "message": "Verificando atualizações...",
                "error": Value::Null,
            });
            state.emit("updater-status", checking);

            let res = client
                .get("https://api.github.com/repos/Adrian-ESoftware/DBDTracker/releases/latest")
                .header("User-Agent", "DBDTracker")
                .header("Accept", "application/vnd.github+json")
                .send()
                .await;

            let payload = match res {
                Ok(resp) if resp.status().is_success() => {
                    let body: Value = resp.json().await.unwrap_or(Value::Null);
                    let tag = body
                        .get("tag_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .trim_start_matches('v')
                        .to_string();
                    let html_url = body
                        .get("html_url")
                        .and_then(|v| v.as_str())
                        .unwrap_or(release_url)
                        .to_string();

                    let parse_ver = |s: &str| -> (u64, u64, u64) {
                        let mut parts = s.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
                        (
                            parts.next().unwrap_or(0),
                            parts.next().unwrap_or(0),
                            parts.next().unwrap_or(0),
                        )
                    };

                    let win_asset_url = body
                        .get("assets")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| {
                            arr.iter().find_map(|a| {
                                let name = a.get("name").and_then(|n| n.as_str()).unwrap_or("");
                                if name.ends_with("-windows-x64-setup.exe") {
                                    a.get("browser_download_url")
                                        .and_then(|u| u.as_str())
                                        .map(|s| s.to_string())
                                } else {
                                    None
                                }
                            })
                        });

                    let can_auto_install = cfg!(target_os = "windows") && win_asset_url.is_some();

                    if !tag.is_empty() && parse_ver(&tag) > parse_ver(current) {
                        json!({
                            "status": "available",
                            "currentVersion": current,
                            "latestVersion": tag,
                            "releaseUrl": html_url,
                            "progress": 0,
                            "canAutoInstall": can_auto_install,
                            "message": format!("Nova versão disponível: v{tag} (atual: v{current})"),
                            "error": Value::Null,
                        })
                    } else {
                        json!({
                            "status": "up-to-date",
                            "currentVersion": current,
                            "latestVersion": if tag.is_empty() { Value::Null } else { json!(tag) },
                            "releaseUrl": html_url,
                            "progress": 0,
                            "canAutoInstall": false,
                            "message": format!("Você está na versão mais recente (v{current})."),
                            "error": Value::Null,
                        })
                    }
                }
                Ok(resp) => json!({
                    "status": "error",
                    "currentVersion": current,
                    "latestVersion": Value::Null,
                    "releaseUrl": release_url,
                    "progress": 0,
                    "canAutoInstall": false,
                    "message": format!("Falha ao verificar atualizações (HTTP {}).", resp.status().as_u16()),
                    "error": format!("HTTP {}", resp.status().as_u16()),
                }),
                Err(e) => json!({
                    "status": "error",
                    "currentVersion": current,
                    "latestVersion": Value::Null,
                    "releaseUrl": release_url,
                    "progress": 0,
                    "canAutoInstall": false,
                    "message": "Erro de rede ao verificar atualizações.",
                    "error": e.to_string(),
                }),
            };

            state.emit("updater-status", payload.clone());
            Ok(payload)
        }
        "install_update" => {
            #[cfg(not(target_os = "windows"))]
            {
                let _ = state.emit(
                    "updater-status",
                    json!({
                        "status": "error",
                        "currentVersion": env!("CARGO_PKG_VERSION"),
                        "latestVersion": Value::Null,
                        "releaseUrl": "https://github.com/Adrian-ESoftware/DBDTracker/releases/latest",
                        "progress": 0,
                        "canAutoInstall": false,
                        "message": "Instalação automática disponível apenas no Windows.",
                        "error": "unsupported_os",
                    }),
                );
                return Ok(Value::Null);
            }

            #[cfg(target_os = "windows")]
            {
                let current = env!("CARGO_PKG_VERSION");
                let release_url = "https://github.com/Adrian-ESoftware/DBDTracker/releases/latest";
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(180))
                    .build()
                    .unwrap_or_default();

                let rel_resp = client
                    .get("https://api.github.com/repos/Adrian-ESoftware/DBDTracker/releases/latest")
                    .header("User-Agent", "DBDTracker")
                    .header("Accept", "application/vnd.github+json")
                    .send()
                    .await?;

                if !rel_resp.status().is_success() {
                    anyhow::bail!("Falha ao obter metadados da release (HTTP {})", rel_resp.status().as_u16());
                }
                let body: Value = rel_resp.json().await?;
                let tag = body
                    .get("tag_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("latest")
                    .trim()
                    .trim_start_matches('v')
                    .to_string();
                let html_url = body
                    .get("html_url")
                    .and_then(|v| v.as_str())
                    .unwrap_or(release_url)
                    .to_string();
                let asset = body
                    .get("assets")
                    .and_then(|v| v.as_array())
                    .and_then(|arr| {
                        arr.iter().find_map(|a| {
                            let name = a.get("name").and_then(|n| n.as_str())?;
                            let url = a.get("browser_download_url").and_then(|u| u.as_str())?;
                            if name.ends_with("-windows-x64-setup.exe") {
                                Some((name.to_string(), url.to_string()))
                            } else {
                                None
                            }
                        })
                    })
                    .ok_or_else(|| anyhow::anyhow!("Instalador Windows não encontrado na release v{tag}"))?;

                let (asset_name, download_url) = asset;
                state.emit(
                    "updater-status",
                    json!({
                        "status": "downloading",
                        "currentVersion": current,
                        "latestVersion": tag,
                        "releaseUrl": html_url,
                        "progress": 0,
                        "canAutoInstall": true,
                        "message": format!("Baixando v{tag}... 0%"),
                        "error": Value::Null,
                    }),
                );

                let dl_resp = client
                    .get(&download_url)
                    .header("User-Agent", "DBDTracker")
                    .send()
                    .await?;
                if !dl_resp.status().is_success() {
                    anyhow::bail!("Falha ao baixar instalador (HTTP {})", dl_resp.status().as_u16());
                }
                let total_bytes = dl_resp.content_length().unwrap_or(0);
                let installer_path = std::env::temp_dir().join(&asset_name);

                let mut file = tokio::fs::File::create(&installer_path).await?;
                let mut stream = dl_resp.bytes_stream();
                let mut downloaded: u64 = 0;
                let mut last_pct: u64 = 0;

                while let Some(chunk_res) = stream.next().await {
                    let chunk = chunk_res?;
                    tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await?;
                    downloaded += chunk.len() as u64;
                    if total_bytes > 0 {
                        let pct = ((downloaded * 100) / total_bytes).min(100);
                        if pct >= last_pct + 5 || pct == 100 {
                            last_pct = pct;
                            state.emit(
                                "updater-status",
                                json!({
                                    "status": "downloading",
                                    "currentVersion": current,
                                    "latestVersion": tag,
                                    "releaseUrl": html_url,
                                    "progress": pct,
                                    "canAutoInstall": true,
                                    "message": format!("Baixando v{tag}... {pct}%"),
                                    "error": Value::Null,
                                }),
                            );
                        }
                    }
                }
                tokio::io::AsyncWriteExt::flush(&mut file).await?;
                drop(file);

                state.emit(
                    "updater-status",
                    json!({
                        "status": "installing",
                        "currentVersion": current,
                        "latestVersion": tag,
                        "releaseUrl": html_url,
                        "progress": 100,
                        "canAutoInstall": true,
                        "message": format!("Instalando v{tag} e reiniciando..."),
                        "error": Value::Null,
                    }),
                );

                let exe_path = std::env::current_exe().unwrap_or_else(|_| {
                    std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
                        .join("DBD Tracker")
                        .join("dbd-tracker.exe")
                });
                let installer_escaped = installer_path.display().to_string().replace('\'', "''");
                let exe_escaped = exe_path.display().to_string().replace('\'', "''");
                let ps_script = format!(
                    "Start-Sleep -Seconds 1; Stop-Process -Name 'dbd-tracker','dbd-ui' -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 500; Start-Process -FilePath '{installer_escaped}' -ArgumentList '/S' -Wait; Remove-Item -Path '{installer_escaped}' -Force -ErrorAction SilentlyContinue; if (Test-Path '{exe_escaped}') {{ Start-Process -FilePath '{exe_escaped}' }}"
                );

                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let _ = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_script])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()?;

                let _ = state.ui_action_tx.send(UiAction::Quit);
                Ok(json!({ "started": true, "version": tag }))
            }
        }
        "open_release_page" => {
            let url = "https://github.com/Adrian-ESoftware/DBDTracker/releases/latest";
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let _ = std::process::Command::new("cmd")
                    .args(["/C", "start", "", url])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn();
            }
            #[cfg(target_os = "macos")]
            {
                let _ = std::process::Command::new("open").arg(url).spawn();
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                let _ = std::process::Command::new("xdg-open").arg(url).spawn();
            }
            Ok(Value::Null)
        }

        other => anyhow::bail!("Comando desconhecido: {other}"),
    }
}
