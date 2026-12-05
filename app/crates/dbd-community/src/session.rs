use chrono::Utc;
use dbd_core::Database;
use dbd_core::models::MatchInput;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommunitySession {
    pub token: String,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub email_confirmed: bool,
    #[serde(default)]
    pub verified_at: Option<i64>,
    #[serde(default)]
    pub user: Option<Value>,
}

pub fn token_hash_prefix(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())[..16].to_string()
}

pub fn load_stored_session(session_path: &Path) -> Option<CommunitySession> {
    let raw = fs::read_to_string(session_path).ok()?;
    let root: Value = serde_json::from_str(&raw).ok()?;
    let cs_val = root.get("community_session")?;
    let session: CommunitySession = match cs_val {
        Value::String(s) => serde_json::from_str(s).ok()?,
        Value::Object(_) => serde_json::from_value(cs_val.clone()).ok()?,
        _ => return None,
    };
    if session.token.trim().is_empty() {
        None
    } else {
        Some(session)
    }
}

pub fn save_stored_session(session_path: &Path, session: Option<&CommunitySession>) -> anyhow::Result<()> {
    let mut root: Map<String, Value> = if session_path.exists() {
        fs::read_to_string(session_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    } else {
        Map::new()
    };

    if let Some(s) = session {
        // Keep exact stringified format compatible with Electron community.js
        let encoded = serde_json::to_string(s)?;
        root.insert("community_session".to_string(), Value::String(encoded));
    } else {
        root.remove("community_session");
    }

    if let Some(parent) = session_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = session_path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string(&Value::Object(root))?)?;
    fs::rename(&tmp, session_path)?;
    Ok(())
}

/// Imports `community_synced_keys_*` from legacy `community-session.json` into SQLite
/// `community_synced_matches` table (idempotent).
pub fn import_legacy_synced_keys_to_db(session_path: &Path, db: &mut Database) -> anyhow::Result<usize> {
    if !session_path.exists() {
        return Ok(0);
    }
    let raw = fs::read_to_string(session_path)?;
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&raw) else {
        return Ok(0);
    };

    let now_iso = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut imported = 0usize;
    let tx = db.conn.transaction()?;
    {
        let mut stmt = tx.prepare(
            "INSERT OR IGNORE INTO community_synced_matches (token_hash, match_key, synced_at)
             VALUES (?, ?, ?)",
        )?;
        for (k, v) in &root {
            let Some(prefix) = k.strip_prefix("community_synced_keys_") else {
                continue;
            };
            let arr_opt: Option<Vec<String>> = match v {
                Value::String(s) => serde_json::from_str(s).ok(),
                Value::Array(_) => serde_json::from_value(v.clone()).ok(),
                _ => None,
            };
            if let Some(keys) = arr_opt {
                for mk in keys {
                    if !mk.trim().is_empty() {
                        imported += stmt.execute(params![prefix, mk, now_iso])?;
                    }
                }
            }
        }
    }
    tx.commit()?;
    Ok(imported)
}

/// Shrinks `community-session.json` by importing synced keys into SQLite first,
/// then keeping only `community_session` in the JSON file (reclaiming ~1.1 MB).
pub fn cleanup_legacy_session_file(session_path: &Path, db: &mut Database) -> anyhow::Result<(u64, u64, usize)> {
    let before = fs::metadata(session_path).map(|m| m.len()).unwrap_or(0);
    let imported = import_legacy_synced_keys_to_db(session_path, db)?;
    let session = load_stored_session(session_path);
    let mut clean_root = Map::new();
    if let Some(s) = session {
        clean_root.insert(
            "community_session".to_string(),
            Value::String(serde_json::to_string(&s)?),
        );
    }
    if let Some(parent) = session_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = session_path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string(&Value::Object(clean_root))?)?;
    fs::rename(&tmp, session_path)?;
    let after = fs::metadata(session_path).map(|m| m.len()).unwrap_or(0);
    Ok((before, after, imported))
}

pub fn community_match_key(m: &MatchInput) -> String {
    let official_id = m.source_id.as_deref().unwrap_or("").trim();
    let played_at = m.played_at.trim();
    let role = m.role.trim();
    let character_id = m.character.as_deref().unwrap_or("").trim();
    let map_id = m.map.as_deref().unwrap_or("").trim();
    format!("{official_id}|{played_at}|{role}|{character_id}|{map_id}")
}

pub fn load_synced_keys(db: &Database, token: &str) -> anyhow::Result<HashSet<String>> {
    let prefix = token_hash_prefix(token);
    let mut stmt = db
        .conn
        .prepare("SELECT match_key FROM community_synced_matches WHERE token_hash = ?")?;
    let keys = stmt
        .query_map(params![prefix], |r| r.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    Ok(keys)
}

pub fn mark_matches_synced(db: &mut Database, token: &str, matches: &[MatchInput]) -> anyhow::Result<()> {
    if matches.is_empty() {
        return Ok(());
    }
    let prefix = token_hash_prefix(token);
    let now_iso = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let tx = db.conn.transaction()?;
    {
        let mut stmt = tx.prepare(
            "INSERT OR IGNORE INTO community_synced_matches (token_hash, match_key, synced_at)
             VALUES (?, ?, ?)",
        )?;
        for m in matches {
            if !m.played_at.is_empty() && (m.role == "survivor" || m.role == "killer") {
                stmt.execute(params![prefix, community_match_key(m), now_iso])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn imports_and_cleans_legacy_session_json() {
        let tmp = tempfile::tempdir().unwrap();
        let sess_path = tmp.path().join("community-session.json");
        let legacy = json!({
            "sb-old-auth": "junk",
            "community_session": serde_json::to_string(&json!({
                "token": "dbd_abc123",
                "user_id": "u1",
                "email": "a@b.com",
                "email_confirmed": true
            })).unwrap(),
            "community_synced_keys_deadbeef": serde_json::to_string(&vec!["k1", "k2"]).unwrap()
        });
        fs::write(&sess_path, legacy.to_string()).unwrap();

        let mut db = Database::open_in_memory(None).unwrap();
        let (before, after, imported) = cleanup_legacy_session_file(&sess_path, &mut db).unwrap();
        assert_eq!(imported, 2);
        assert!(after < before);
        let loaded = load_stored_session(&sess_path).unwrap();
        assert_eq!(loaded.token, "dbd_abc123");
    }
}
