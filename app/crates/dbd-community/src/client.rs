use crate::session::{
    CommunitySession, community_match_key, load_stored_session, load_synced_keys,
    mark_matches_synced, save_stored_session,
};
use chrono::Utc;
use dbd_core::Database;
use dbd_core::models::{KillerInfo, Loadout, MatchInput, Participant};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use uuid::Uuid;

pub const DEFAULT_COMMUNITY_API_URL: &str = "https://dbd-tracker-community.nbp-server.workers.dev";
const MAX_MATCHES_PER_UPLOAD: usize = 100;
const SESSION_VERIFY_TTL_MS: i64 = 6 * 60 * 60 * 1000;
const BACKUP_SUMMARY_CACHE_TTL_MS: i64 = 5 * 60 * 1000;
const STATS_CACHE_TTL_MS: i64 = 10 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityStatus {
    pub configured: bool,
    pub enabled: bool,
    pub syncing: bool,
    pub email: Option<String>,
    pub pending_email: Option<String>,
    pub official_email: Option<String>,
    pub email_confirmed: bool,
    pub message: String,
}

impl Default for CommunityStatus {
    fn default() -> Self {
        Self {
            configured: true,
            enabled: false,
            syncing: false,
            email: None,
            pending_email: None,
            official_email: None,
            email_confirmed: false,
            message: "Contribuição desativada.".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSummary {
    pub total_matches: usize,
    pub last_match_at: Option<String>,
    #[serde(default)]
    pub local_matches: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadSummary {
    pub accepted: usize,
    pub uploaded: usize,
    pub skipped: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkEmailResult {
    pub email: Option<String>,
    pub email_confirmed: bool,
    pub recovered: bool,
    pub total_matches: usize,
}

struct CachedValue<T> {
    val: T,
    expires_at_ms: i64,
}

pub struct CommunityClient {
    base_url: String,
    session_path: PathBuf,
    http: reqwest::Client,
    backup_cache: Arc<Mutex<Option<CachedValue<BackupSummary>>>>,
    stats_cache: Arc<Mutex<Option<CachedValue<Value>>>>,
}

impl CommunityClient {
    pub fn new(api_url: Option<&str>, session_path: PathBuf) -> Self {
        let base_url = resolve_base_url(api_url.unwrap_or(DEFAULT_COMMUNITY_API_URL));
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_default();
        Self {
            base_url,
            session_path,
            http,
            backup_cache: Arc::new(Mutex::new(None)),
            stats_cache: Arc::new(Mutex::new(None)),
        }
    }

    pub fn get_session(&self) -> Option<CommunitySession> {
        load_stored_session(&self.session_path)
    }

    pub async fn ensure_session(&self, force_verify: bool) -> anyhow::Result<CommunitySession> {
        let now_ms = Utc::now().timestamp_millis();
        if let Some(existing) = self.get_session() {
            if !force_verify {
                if let Some(v_at) = existing.verified_at {
                    if now_ms - v_at < SESSION_VERIFY_TTL_MS {
                        return Ok(existing);
                    }
                }
            }

            let resp = self
                .http
                .post(format!("{}/api/auth/session", self.base_url))
                .header("Authorization", format!("Bearer {}", existing.token))
                .header("Content-Type", "application/json")
                .send()
                .await;

            match resp {
                Ok(r) if r.status().is_success() => {
                    let data: Value = r.json().await.unwrap_or(Value::Null);
                    let token = data
                        .get("token")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&existing.token)
                        .to_string();
                    let email = data
                        .get("email")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .or(existing.email.clone());
                    let email_confirmed = data
                        .get("email_confirmed")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(existing.email_confirmed);
                    let user_id = data
                        .get("user_id")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .or(existing.user_id.clone());

                    let session = CommunitySession {
                        token: token.clone(),
                        access_token: Some(token),
                        user_id,
                        email,
                        email_confirmed,
                        verified_at: Some(now_ms),
                        user: existing.user.clone(),
                    };
                    let _ = save_stored_session(&self.session_path, Some(&session));
                    return Ok(session);
                }
                _ => {
                    return Ok(existing);
                }
            }
        }

        // Create new anonymous session
        let r = self
            .http
            .post(format!("{}/api/auth/session", self.base_url))
            .header("Content-Type", "application/json")
            .send()
            .await?;

        let status = r.status();
        let data: Value = r.json().await.unwrap_or(Value::Null);
        let Some(token) = data.get("token").and_then(|v| v.as_str()).map(|s| s.to_string()) else {
            let err = data.get("error").and_then(|v| v.as_str()).unwrap_or("unknown");
            anyhow::bail!("Falha ao registrar sessão anônima: {err} ({status})");
        };

        let session = CommunitySession {
            token: token.clone(),
            access_token: Some(token),
            user_id: data.get("user_id").and_then(|v| v.as_str()).map(|s| s.to_string()),
            email: data.get("email").and_then(|v| v.as_str()).map(|s| s.to_string()),
            email_confirmed: data.get("email_confirmed").and_then(|v| v.as_bool()).unwrap_or(false),
            verified_at: Some(now_ms),
            user: None,
        };
        save_stored_session(&self.session_path, Some(&session))?;
        Ok(session)
    }

    pub async fn link_email(&self, email: &str) -> anyhow::Result<LinkEmailResult> {
        let mut session = self.ensure_session(false).await?;
        let r = self
            .http
            .post(format!("{}/api/auth/link-email", self.base_url))
            .header("Authorization", format!("Bearer {}", session.token))
            .header("Content-Type", "application/json")
            .json(&json!({ "email": email }))
            .send()
            .await?;

        let status = r.status();
        let body: Value = r.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let err = body.get("error").and_then(|v| v.as_str()).unwrap_or("erro");
            anyhow::bail!("Falha ao vincular e-mail: {err} ({status})");
        }

        if let Some(tok) = body.get("token").and_then(|v| v.as_str()) {
            session.token = tok.to_string();
            session.access_token = Some(tok.to_string());
        }
        if let Some(uid) = body.get("user_id").and_then(|v| v.as_str()) {
            session.user_id = Some(uid.to_string());
        }
        session.email = body
            .get("email")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| Some(email.to_string()));
        session.email_confirmed = body
            .get("email_confirmed")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        session.verified_at = Some(Utc::now().timestamp_millis());
        save_stored_session(&self.session_path, Some(&session))?;
        *self.backup_cache.lock().await = None;

        Ok(LinkEmailResult {
            email: session.email,
            email_confirmed: session.email_confirmed,
            recovered: body.get("recovered").and_then(|v| v.as_bool()).unwrap_or(false),
            total_matches: body.get("total_matches").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
        })
    }

    pub async fn recover_account(&self, email: &str) -> anyhow::Result<LinkEmailResult> {
        let r = self
            .http
            .post(format!("{}/api/auth/recover", self.base_url))
            .header("Content-Type", "application/json")
            .json(&json!({ "email": email }))
            .send()
            .await?;

        let status = r.status();
        let body: Value = r.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let err = body.get("error").and_then(|v| v.as_str()).unwrap_or("erro");
            anyhow::bail!("{err} (HTTP {status})");
        }

        let token = body
            .get("token")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("Token ausente na resposta"))?
            .to_string();

        let session = CommunitySession {
            token: token.clone(),
            access_token: Some(token),
            user_id: body.get("user_id").and_then(|v| v.as_str()).map(|s| s.to_string()),
            email: body.get("email").and_then(|v| v.as_str()).map(|s| s.to_string()),
            email_confirmed: body.get("email_confirmed").and_then(|v| v.as_bool()).unwrap_or(true),
            verified_at: Some(Utc::now().timestamp_millis()),
            user: None,
        };
        save_stored_session(&self.session_path, Some(&session))?;
        *self.backup_cache.lock().await = None;

        Ok(LinkEmailResult {
            email: session.email,
            email_confirmed: session.email_confirmed,
            recovered: true,
            total_matches: body.get("total_matches").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
        })
    }

    pub async fn get_backup_summary(&self, force: bool) -> Option<BackupSummary> {
        let session = self.get_session()?;
        let now = Utc::now().timestamp_millis();
        if !force {
            let guard = self.backup_cache.lock().await;
            if let Some(c) = &*guard {
                if now < c.expires_at_ms {
                    return Some(c.val.clone());
                }
            }
        }

        let resp = self
            .http
            .get(format!("{}/api/user/backup-summary", self.base_url))
            .header("Authorization", format!("Bearer {}", session.token))
            .header("Content-Type", "application/json")
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return self.backup_cache.lock().await.as_ref().map(|c| c.val.clone());
        }

        let summary: BackupSummary = resp.json().await.ok()?;
        *self.backup_cache.lock().await = Some(CachedValue {
            val: summary.clone(),
            expires_at_ms: now + BACKUP_SUMMARY_CACHE_TTL_MS,
        });
        Some(summary)
    }

    pub async fn fetch_community_stats(&self, force: bool) -> Value {
        let now = Utc::now().timestamp_millis();
        if !force {
            let guard = self.stats_cache.lock().await;
            if let Some(c) = &*guard {
                if now < c.expires_at_ms {
                    return c.val.clone();
                }
            }
        }

        let fallback = || {
            json!({
                "total_matches": 0,
                "characters": { "survivor": [], "killer": [] },
                "maps": [],
                "killers": [],
                "perks": { "survivor": [], "killer": [] },
                "warning": "temporarily_unavailable"
            })
        };

        let resp = self
            .http
            .get(format!("{}/api/community-stats", self.base_url))
            .header("Content-Type", "application/json")
            .send()
            .await;

        let Ok(r) = resp else {
            return self
                .stats_cache
                .lock()
                .await
                .as_ref()
                .map(|c| c.val.clone())
                .unwrap_or_else(fallback);
        };

        if !r.status().is_success() {
            return self
                .stats_cache
                .lock()
                .await
                .as_ref()
                .map(|c| c.val.clone())
                .unwrap_or_else(fallback);
        }

        let Ok(body) = r.json::<Value>().await else {
            return fallback();
        };

        *self.stats_cache.lock().await = Some(CachedValue {
            val: body.clone(),
            expires_at_ms: now + STATS_CACHE_TTL_MS,
        });
        body
    }

    pub async fn restore_user_matches(&self) -> anyhow::Result<(Vec<MatchInput>, usize, String)> {
        let session = self.ensure_session(false).await?;
        let limit = 500usize;
        let mut offset = 0usize;
        let mut all_matches = Vec::new();
        let mut total = 0usize;

        loop {
            let url = format!(
                "{}/api/user/matches?limit={limit}&offset={offset}",
                self.base_url
            );
            let r = self
                .http
                .get(&url)
                .header("Authorization", format!("Bearer {}", session.token))
                .header("Content-Type", "application/json")
                .send()
                .await?;

            let status = r.status();
            let data: Value = r.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                let err = data.get("error").and_then(|v| v.as_str()).unwrap_or("erro");
                anyhow::bail!("{err} (HTTP {status})");
            }

            let Some(batch) = data.get("matches").and_then(|v| v.as_array()) else {
                break;
            };
            total = data.get("total").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            if batch.is_empty() {
                break;
            }

            for m in batch {
                if let Some(norm) = normalize_cloud_match(m) {
                    all_matches.push(norm);
                }
            }

            let has_more = data.get("has_more").and_then(|v| v.as_bool()).unwrap_or(false);
            if !has_more || all_matches.len() >= total {
                break;
            }
            offset += batch.len();
        }

        Ok((all_matches, total, session.token))
    }

    pub fn pending_matches_for_token(
        &self,
        db: &Database,
        token: &str,
        matches: &[MatchInput],
    ) -> Vec<MatchInput> {
        let synced = load_synced_keys(db, token).unwrap_or_default();
        let mut unique: HashMap<String, MatchInput> = HashMap::new();
        for m in matches {
            if m.played_at.is_empty() || (m.role != "survivor" && m.role != "killer") {
                continue;
            }
            let key = community_match_key(m);
            if !synced.contains(&key) {
                unique.insert(key, m.clone());
            }
        }
        unique.into_values().collect()
    }

    pub async fn upload_pending_batches(
        &self,
        token: &str,
        pending: Vec<MatchInput>,
        total_valid: usize,
    ) -> anyhow::Result<(UploadSummary, Vec<MatchInput>)> {
        let already_skipped = total_valid.saturating_sub(pending.len());
        if pending.is_empty() {
            return Ok((
                UploadSummary {
                    accepted: already_skipped,
                    uploaded: 0,
                    skipped: already_skipped,
                    total: total_valid,
                },
                Vec::new(),
            ));
        }

        let mut uploaded = 0usize;
        let mut skipped = already_skipped;
        let mut synced_or_skipped: Vec<MatchInput> = Vec::new();

        for chunk in pending.chunks(MAX_MATCHES_PER_UPLOAD) {
            self.upload_chunk_recursive(
                token,
                chunk,
                &mut uploaded,
                &mut skipped,
                &mut synced_or_skipped,
            )
            .await?;
        }

        if uploaded > 0 {
            *self.backup_cache.lock().await = None;
        }

        Ok((
            UploadSummary {
                accepted: uploaded + skipped,
                uploaded,
                skipped,
                total: total_valid,
            },
            synced_or_skipped,
        ))
    }

    fn upload_chunk_recursive<'a>(
        &'a self,
        token: &'a str,
        chunk: &'a [MatchInput],
        uploaded: &'a mut usize,
        skipped: &'a mut usize,
        synced_or_skipped: &'a mut Vec<MatchInput>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send + 'a>> {
        Box::pin(async move {
            let submission = build_submission(chunk);
            let resp = self
                .http
                .post(format!("{}/api/community-ingest", self.base_url))
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .json(&submission)
                .send()
                .await?;

            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            if status.is_success() {
                *uploaded += chunk.len();
                synced_or_skipped.extend_from_slice(chunk);
                return Ok(());
            }

            let msg = body
                .get("error")
                .or_else(|| body.get("detail"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let lower = msg.to_ascii_lowercase();
            if status.as_u16() == 429
                || lower.contains("quota")
                || lower.contains("limit")
                || lower.contains("exceeded")
                || lower.contains("rate")
                || lower.contains("cota")
            {
                anyhow::bail!(
                    "Limite diário da nuvem atingido temporariamente. Suas partidas continuam salvas localmente."
                );
            }

            if lower.contains("foreign key")
                || lower.contains("constraint failed")
                || lower.contains("unique constraint")
            {
                if chunk.len() == 1 {
                    *skipped += 1;
                    synced_or_skipped.push(chunk[0].clone());
                    return Ok(());
                }
                let mid = chunk.len() / 2;
                self.upload_chunk_recursive(
                    token,
                    &chunk[..mid],
                    uploaded,
                    skipped,
                    synced_or_skipped,
                )
                .await?;
                self.upload_chunk_recursive(
                    token,
                    &chunk[mid..],
                    uploaded,
                    skipped,
                    synced_or_skipped,
                )
                .await?;
                return Ok(());
            }

            anyhow::bail!("Falha na sincronização: {msg} ({status})");
        })
    }

    pub fn mark_synced(&self, db: &mut Database, token: &str, matches: &[MatchInput]) -> anyhow::Result<()> {
        mark_matches_synced(db, token, matches)
    }
}

fn resolve_base_url(url: &str) -> String {
    let mut base = url.trim().trim_end_matches('/').to_string();
    for suffix in ["/api/community-ingest", "/functions/v1/community-ingest"] {
        if let Some(stripped) = base.strip_suffix(suffix) {
            base = stripped.to_string();
        }
    }
    base.trim_end_matches('/').to_string()
}

fn clean_text(v: Option<&str>) -> Option<String> {
    let s = v?.trim();
    if s.is_empty() {
        None
    } else {
        Some(s.chars().take(160).collect())
    }
}

fn clean_names(items: &[String]) -> Vec<String> {
    items
        .iter()
        .filter_map(|s| clean_text(Some(s)))
        .take(8)
        .collect()
}

fn build_submission(matches: &[MatchInput]) -> Value {
    let sanitized: Vec<Value> = matches
        .iter()
        .map(|m| {
            let raw_kills = m.killer_info.as_ref().and_then(|k| k.kills_count);
            // D1 schema enforces CHECK (kills_count BETWEEN 0 AND 4)
            let kills_count = raw_kills.filter(|&k| (0..=4).contains(&k));
            let lo = m.loadout.as_ref();
            let ki = m.killer_info.as_ref();
            let parts: Vec<Value> = m
                .participants
                .iter()
                .take(5)
                .map(|p| {
                    let role = if p.role == "survivor" || p.role == "killer" {
                        Some(p.role.as_str())
                    } else {
                        None
                    };
                    json!({
                        "character_id": clean_text(p.character.as_deref()),
                        "role": role,
                        "result": clean_text(p.result.as_deref()),
                        "perks": clean_names(&p.perks),
                    })
                })
                .collect();

            json!({
                "official_match_id": clean_text(m.source_id.as_deref()),
                "played_at": m.played_at,
                "role": m.role,
                "character_id": clean_text(m.character.as_deref()),
                "map_id": clean_text(m.map.as_deref()),
                "killer_id": clean_text(ki.and_then(|k| k.killer.as_deref())),
                "result": clean_text(m.result.as_deref()),
                "kills_count": kills_count,
                "duration_sec": m.duration_sec.filter(|&d| (0..=86400).contains(&d)),
                "score": m.score.filter(|&s| (0..=1_000_000).contains(&s)),
                "patch_version": Value::Null,
                "platform": Value::Null,
                "region": Value::Null,
                "player_perks": clean_names(lo.map(|l| l.perks.as_slice()).unwrap_or(&[])),
                "player_item": clean_text(lo.and_then(|l| l.item.as_deref())),
                "player_addons": clean_names(lo.map(|l| l.addons.as_slice()).unwrap_or(&[])),
                "player_offering": clean_text(lo.and_then(|l| l.offering.as_deref())),
                "killer_perks": clean_names(ki.map(|k| k.perks.as_slice()).unwrap_or(&[])),
                "participants": parts,
                "source": "official_stats"
            })
        })
        .collect();

    let payload = json!({ "matches": sanitized });
    let mut hasher = Sha256::new();
    hasher.update(payload.to_string().as_bytes());
    let payload_hash = hex::encode(hasher.finalize());

    json!({
        "id": Uuid::new_v4().to_string(),
        "payload_hash": payload_hash,
        "match_count": matches.len(),
        "payload": payload
    })
}

pub fn normalize_cloud_match(m: &Value) -> Option<MatchInput> {
    let obj = m.as_object()?;
    let played_at = obj.get("played_at")?.as_str()?.to_string();
    let role = obj.get("role")?.as_str()?.to_string();

    let lo_obj = obj.get("loadout").and_then(|v| v.as_object());
    let ki_obj = obj.get("killer_info").and_then(|v| v.as_object());

    let extract_str_vec = |v: Option<&Value>| -> Vec<String> {
        v.and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|i| i.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };

    let perks = lo_obj
        .and_then(|l| l.get("perks"))
        .or_else(|| obj.get("player_perks"))
        .map(|v| extract_str_vec(Some(v)))
        .unwrap_or_default();
    let addons = lo_obj
        .and_then(|l| l.get("addons"))
        .or_else(|| obj.get("player_addons"))
        .map(|v| extract_str_vec(Some(v)))
        .unwrap_or_default();
    let killer_perks = ki_obj
        .and_then(|k| k.get("perks"))
        .or_else(|| obj.get("killer_perks"))
        .map(|v| extract_str_vec(Some(v)))
        .unwrap_or_default();

    let killer_name = ki_obj
        .and_then(|k| k.get("killer"))
        .or_else(|| obj.get("killer_id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let kills_count = ki_obj
        .and_then(|k| k.get("kills_count"))
        .or_else(|| obj.get("kills_count"))
        .and_then(|v| v.as_i64());

    let has_killer = killer_name.is_some() || kills_count.is_some() || !killer_perks.is_empty();

    let participants = obj
        .get("participants")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|p| Participant {
                    character: p
                        .get("character")
                        .or_else(|| p.get("character_id"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    role: p
                        .get("role")
                        .and_then(|v| v.as_str())
                        .unwrap_or("survivor")
                        .to_string(),
                    result: p.get("result").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    score: p.get("score").and_then(|v| v.as_i64()),
                    perks: extract_str_vec(p.get("perks")),
                    item: p.get("item").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    addons: extract_str_vec(p.get("addons")),
                    offering: p.get("offering").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    character_image: None,
                })
                .collect()
        })
        .unwrap_or_default();

    Some(MatchInput {
        id: obj.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()),
        source_id: obj
            .get("source_id")
            .or_else(|| obj.get("official_match_id"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        played_at,
        role,
        character: obj
            .get("character")
            .or_else(|| obj.get("character_id"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        map: obj
            .get("map")
            .or_else(|| obj.get("map_id"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        map_realm: obj
            .get("map_realm")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        duration_sec: obj.get("duration_sec").and_then(|v| v.as_i64()),
        result: obj.get("result").and_then(|v| v.as_str()).map(|s| s.to_string()),
        score: obj.get("score").and_then(|v| v.as_i64()),
        game_type: None,
        loadout: Some(Loadout {
            perks,
            item: lo_obj
                .and_then(|l| l.get("item"))
                .or_else(|| obj.get("player_item"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            addons,
            offering: lo_obj
                .and_then(|l| l.get("offering"))
                .or_else(|| obj.get("player_offering"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        }),
        killer_info: if has_killer {
            Some(KillerInfo {
                killer: killer_name,
                kills_count,
                perks: killer_perks,
                addons: extract_str_vec(ki_obj.and_then(|k| k.get("addons"))),
                offering: ki_obj
                    .and_then(|k| k.get("offering"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
            })
        } else {
            None
        },
        participants,
        raw: None,
    })
}
