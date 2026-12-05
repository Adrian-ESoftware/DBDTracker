use crate::state::AppState;
use chrono::Utc;
use dbd_collector::{extract_auth_token, CollectorStatus};
use dbd_community::session::{load_synced_keys, mark_matches_synced};
use serde_json::{json, Value};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub async fn run_auth_helper(silent: bool) -> anyhow::Result<Value> {
    let helper = AppState::find_ui_binary();
    let arg = if silent { "--silent" } else { "--login" };
    let mut cmd = tokio::process::Command::new(&helper);
    cmd.arg(arg).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(target_os = "linux")]
    {
        cmd.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    let output = cmd.output().await?;
    if !output.status.success() {
        anyhow::bail!("dbd-ui ({arg}) encerrou sem capturar sessão");
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        .rev()
        .find(|l| l.trim().starts_with('{'))
        .ok_or_else(|| anyhow::anyhow!("Saída vazia do dbd-ui"))?;
    let val: Value = serde_json::from_str(line.trim())?;
    if extract_auth_token(&val).is_none() {
        anyhow::bail!("Token inválido retornado pelo dbd-ui");
    }
    Ok(val)
}

pub async fn sync_community_pending(state: &Arc<AppState>) -> anyhow::Result<(usize, usize)> {
    let enabled = state.config.lock().await.community_opt_in;
    if !enabled {
        return Ok((0, 0));
    }
    {
        let mut cs = state.community_status.write().await;
        cs.enabled = true;
        cs.syncing = true;
        cs.message = "Sincronizando partidas com a comunidade...".to_string();
        state.emit("community-status", serde_json::to_value(&*cs).unwrap_or(Value::Null));
    }

    let sess = state.community.ensure_session(false).await?;
    let (unsynced, synced_len) = {
        let db = state.db.lock().unwrap();
        let all = db.get_all_saved_matches_for_sync()?;
        let synced = load_synced_keys(&db, &sess.token).unwrap_or_default();
        let unsynced: Vec<_> = all
            .into_iter()
            .filter(|m| !synced.contains(&dbd_community::community_match_key(m)))
            .collect();
        (unsynced, synced.len())
    };
    let total_valid = unsynced.len() + synced_len;
    let uploaded = if !unsynced.is_empty() {
        let (summary, uploaded_matches) = state
            .community
            .upload_pending_batches(&sess.token, unsynced, total_valid)
            .await?;
        if !uploaded_matches.is_empty() {
            let mut db = state.db.lock().unwrap();
            let _ = mark_matches_synced(&mut db, &sess.token, &uploaded_matches);
        }
        summary.uploaded
    } else {
        0
    };

    {
        let mut cs = state.community_status.write().await;
        cs.enabled = true;
        cs.syncing = false;
        cs.email = sess.email.clone();
        cs.email_confirmed = sess.email_confirmed;
        cs.message = if uploaded > 0 {
            format!("+{uploaded} partidas enviadas ({total_valid} sincronizadas)")
        } else {
            format!("Sincronizado ({total_valid} partidas)")
        };
        state.emit("community-status", serde_json::to_value(&*cs).unwrap_or(Value::Null));
    }

    Ok((uploaded, total_valid))
}

pub async fn run_collect_cycle(state: &Arc<AppState>, force_silent_refresh: bool) -> CollectorStatus {
    {
        let mut st = state.collector_status.write().await;
        st.collecting = true;
        st.message = "Coletando partidas na BHVR...".to_string();
        state.emit("collector-status", serde_json::to_value(&*st).unwrap_or(Value::Null));
    }

    let (mut auth_store, provider, known_email) = {
        let cfg = state.config.lock().await;
        (
            cfg.auth_store.clone(),
            cfg.provider.clone(),
            cfg.user_email.clone(),
        )
    };

    if (auth_store.is_none() || force_silent_refresh)
        && !state.auth_busy.swap(true, Ordering::AcqRel)
    {
        let res = run_auth_helper(true).await;
        state.auth_busy.store(false, Ordering::Release);
        if let Ok(captured) = res {
            let mut cfg = state.config.lock().await;
            cfg.auth_store = Some(captured.clone());
            let _ = cfg.save(&state.paths.config_path());
            auth_store = Some(captured);
        }
    }

    let Some(store_val) = auth_store else {
        let mut st = state.collector_status.write().await;
        st.collecting = false;
        st.logged_in = false;
        st.message = "Faça login na conta BHVR para coletar partidas.".to_string();
        let snap = st.clone();
        state.emit("collector-status", serde_json::to_value(&snap).unwrap_or(Value::Null));
        return snap;
    };

    let needs_full = state.db.lock().unwrap().count_matches().unwrap_or(0) == 0;
    let outcome = state
        .bhvr
        .collect_once(
            &store_val,
            provider.as_deref().unwrap_or("steam"),
            needs_full,
            known_email.as_deref(),
        )
        .await;

    if outcome.unauthorized {
        if !force_silent_refresh && !state.auth_busy.swap(true, Ordering::AcqRel) {
            let silent_res = run_auth_helper(true).await;
            state.auth_busy.store(false, Ordering::Release);
            if let Ok(captured) = silent_res {
                {
                    let mut cfg = state.config.lock().await;
                    cfg.auth_store = Some(captured);
                    let _ = cfg.save(&state.paths.config_path());
                }
                return Box::pin(run_collect_cycle(state, true)).await;
            }
        }
        let mut st = state.collector_status.write().await;
        st.collecting = false;
        st.logged_in = false;
        st.message = "Sessão BHVR expirada. Clique em Login BHVR.".to_string();
        let snap = st.clone();
        state.emit("collector-status", serde_json::to_value(&snap).unwrap_or(Value::Null));
        return snap;
    }

    if let Some(err) = outcome.error_message {
        let mut st = state.collector_status.write().await;
        st.collecting = false;
        st.message = format!("Erro na coleta: {err}");
        let snap = st.clone();
        state.emit("collector-status", serde_json::to_value(&snap).unwrap_or(Value::Null));
        return snap;
    }

    if let Some(ref em) = outcome.user_email {
        state.db.lock().unwrap().set_user_email(Some(em.clone()));
        let mut cfg = state.config.lock().await;
        if cfg.user_email.as_deref() != Some(em.as_str()) {
            cfg.user_email = Some(em.clone());
            let _ = cfg.save(&state.paths.config_path());
        }
    }

    let (inserted, total) = {
        let mut db = state.db.lock().unwrap();
        let inserted = db
            .ingest_matches(&outcome.matches)
            .map(|r| r.inserted)
            .unwrap_or(0);
        for sec in &outcome.official_sections {
            let _ = db.ingest_official_sections(sec);
        }
        if !outcome.snapshots.is_empty() {
            let _ = db.ingest_snapshots(&outcome.snapshots);
        }
        let total = db.count_matches().unwrap_or(0);
        (inserted, total)
    };

    let snap = {
        let mut st = state.collector_status.write().await;
        st.collecting = false;
        st.logged_in = true;
        st.last_run = Some(Utc::now().to_rfc3339());
        st.user_email = outcome.user_email.or(known_email);
        st.message = if inserted > 0 {
            format!("+{inserted} nova(s) partida(s) salva(s)!")
        } else {
            format!("Sincronizado ({total} partidas)")
        };
        st.clone()
    };

    state.emit("collector-status", serde_json::to_value(&snap).unwrap_or(Value::Null));
    if inserted > 0 || !outcome.official_sections.is_empty() {
        state.emit("data-changed", json!({ "inserted": inserted, "total": total }));
    }

    let _ = sync_community_pending(state).await;
    snap
}
